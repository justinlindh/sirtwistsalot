//! The API over real HTTP and WebSocket connections, on the pretend machine and a real database.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use futures_util::{SinkExt, StreamExt};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio::time::sleep;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::{Error as SocketError, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async};
use tracing_subscriber::prelude::*;
use twist_api::{
    CameraId, MockAction, MockMatAction, MockMatKind, MockScenario, MockState, Mode, Press, Problem, Time,
    TimeSource,
};
use twist_cube::Cube;
use twist_machine::Machine;
use twist_machine::brains::Planner;
use twist_machine::fakes::{FakePlanner, MemoryStore, Rig, Trouble};
use twist_machine::store::Store;
use twist_protocol::frame::{Decoder, encode};
use twist_screen::{Choice, FromScreen, PROTOCOL_VERSION, ToScreen};
use twist_server::cubes::{Cubes, NoRadio};
use twist_server::duel::Duels;
use twist_server::famous::{Famous, mock};
use twist_server::logs::Logs;
use twist_server::mats;
use twist_server::race::Races;
use twist_server::receivers::Receivers;
use twist_server::screen::{self, About, socket::SocketPort};
use twist_server::store::SqliteStore;
use twist_server::store::times::NewTime;
use twist_server::system::{Control, NoControl, Order, Vitals};
use twist_server::{App, Panel, hands, router, solves};
use twist_sim::air::{MockAir, PASSWORD};
use twist_sim::mat::MockMat;
use twist_sim::world::{SharedWorld, World};
use twist_wifi::{Keeper, Times};

#[derive(Default)]
struct Orders(Mutex<Vec<Order>>);

impl Control for Orders {
    fn order(&self, order: Order) -> Result<(), Problem> {
        self.0.lock().unwrap().push(order);
        Ok(())
    }
}

struct FakePanel(watch::Sender<MockState>);

#[async_trait]
impl Panel for FakePanel {
    async fn act(&self, action: MockAction) -> Result<(), Problem> {
        if let MockAction::Lid { closed } = action {
            self.0.send_modify(|s| s.lid_closed = closed);
        }
        Ok(())
    }

    fn state(&self) -> watch::Receiver<MockState> {
        self.0.subscribe()
    }

    fn scenarios(&self) -> Vec<MockScenario> {
        vec![MockScenario { id: "first".into(), name: "First power-up".into(), about: String::new() }]
    }
}

fn no_mat() -> twist_api::MockMat {
    twist_api::MockMat {
        plugged: false,
        kind: MockMatKind::Full,
        thousandths: true,
        noisy: false,
        hands: [false; 2],
        ready: false,
        running: false,
        ms: 0,
    }
}

struct Site {
    rig: Rig,
    store: Arc<SqliteStore>,
    /// Not plugged in.
    mat: Arc<MockMat>,
    /// Without a handle, the machine would end tidily, which a power cut doesn't let it.
    _machine: Machine,
    address: String,
    client: reqwest::Client,
    server: tokio::task::JoinHandle<()>,
    logs: Logs,
}

fn scrambled(text: &str) -> Cube {
    Cube::solved().turned(FakePlanner.parse(text).unwrap().turns)
}

async fn wait(ms: u64) {
    sleep(Duration::from_millis(ms)).await;
}

impl Site {
    async fn with(
        folder: &Path,
        control: Arc<dyn Control>,
        panel: Option<Arc<dyn Panel>>,
        wifi: Option<Keeper>,
    ) -> Site {
        let store = Arc::new(SqliteStore::open(folder, "test").unwrap());
        if store.load().unwrap().calibration.is_none() {
            let ready = MemoryStore::calibrated();
            let ready = ready.memory();
            store.save_calibration(ready.calibration.as_ref().unwrap(), 1).unwrap();
            store.save_settings(&ready.settings[0], 1, &[]).unwrap();
        }
        let rig = Rig::default();
        let machine = rig.machine(store.clone());
        hands::follow(machine.clone(), store.clone());
        let famous = Famous::open(store.clone(), Arc::new(|| 1_000_000), mock::lists()).unwrap();
        // As on a machine where nothing of the kind is there. That may never disturb anything else.
        let ports = vec!["/no/such/port".into(), "/no/such/other".into()];
        let receivers = Receivers::new(ports, Some(Arc::new(NoRadio)));
        let cubes = Cubes::start(receivers.radios(None), machine.clone(), store.clone());
        let races = Races::start(machine.clone(), store.clone());
        let clocks = solves::follow(&cubes, store.clone(), races.cubes_clock()).0;
        let mat = MockMat::new();
        let mats = mats::start(receivers.jacks(Some(mat.clone())), mats::keep_in(store.clone()), rig.clock());
        let duels = Duels::start(machine.clone(), store.clone(), cubes.clone(), mats.clone());
        let mock_screen = panel.is_some().then(|| Arc::new(SocketPort::default()));
        let screen = match &mock_screen {
            Some(port) => {
                let url = "http://127.0.0.1".into();
                let about = About {
                    famous: famous.clone(),
                    races: races.clone(),
                    clocks: clocks.clone(),
                    cubes: cubes.clone(),
                    duels: duels.clone(),
                    wifi: None,
                    version: "1.2.3".into(),
                    url,
                    mock: true,
                    time_of_day: Arc::new(|| None),
                    gadgets: watch::channel(Default::default()).1,
                    vitals: Vitals::start(),
                    data: folder.into(),
                    programs: None,
                };
                screen::start(machine.clone(), store.clone(), port.clone(), about)
            }
            None => watch::channel(None).1,
        };
        let logs = Logs::default();
        let app = App {
            screen,
            clocks,
            duels,
            mats,
            races,
            cubes,
            machine: machine.clone(),
            store: store.clone(),
            famous,
            logs: logs.clone(),
            mode: Mode {
                mock_motion: true,
                mock_cameras: true,
                mock_screen: mock_screen.is_some(),
                mock_smart_cubes: false,
                version: "1.2.3".into(),
            },
            control,
            vitals: Vitals::start(),
            storage: Default::default(),
            data: folder.into(),
            panel,
            wifi,
            url: "http://127.0.0.1".into(),
            mock_screen,
            receivers,
        };
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let server = tokio::spawn(async move { axum::serve(listener, router(Arc::new(app))).await.unwrap() });
        Site { rig, store, mat, _machine: machine, address, client: reqwest::Client::new(), server, logs }
    }

    async fn new(folder: &Path) -> Site {
        Site::with(folder, Arc::new(NoControl), None, None).await
    }

    async fn with_panel(folder: &Path) -> Site {
        let blank = MockState {
            lid_closed: false,
            lever_closed: false,
            heat_tripped: false,
            power_on: true,
            cube: None,
            up: twist_api::Face::U,
            front: twist_api::Face::F,
            tips: twist_api::Tips::Claw,
            filament: twist_api::Filament::AsDrawn,
            faults: Vec::new(),
            speed: 1.0,
            scenario: None,
            pi_on: true,
            start_trouble: None,
            away: false,
            mat: no_mat(),
            smart: Vec::new(),
        };
        let panel = Arc::new(FakePanel(watch::channel(blank).0));
        Site::with(folder, Arc::new(NoControl), Some(panel), None).await
    }

    /// With a cube inside, closed.
    async fn ready(folder: &Path, cube: Cube) -> Site {
        let site = Site::new(folder).await;
        site.load(cube).await;
        site
    }

    async fn load(&self, cube: Cube) {
        self.rig.open();
        self.rig.put_cube(cube);
        wait(1200).await;
        self.rig.close();
        wait(100).await;
    }

    async fn send(&self, method: Method, path: &str, body: Option<Value>) -> (StatusCode, Value) {
        let mut request = self.client.request(method, format!("http://{}/api{path}", self.address));
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request.send().await.unwrap();
        let status = response.status();
        let text = response.text().await.unwrap();
        (status, serde_json::from_str(&text).unwrap_or(Value::Null))
    }

    async fn get(&self, path: &str) -> Value {
        let (status, body) = self.send(Method::GET, path, None).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        body
    }

    async fn post(&self, path: &str, body: Value) -> (StatusCode, Value) {
        self.send(Method::POST, path, Some(body)).await
    }

    async fn socket(&self) -> Socket {
        let mut socket = Socket(connect_async(format!("ws://{}/api/ws", self.address)).await.unwrap().0);
        assert_eq!(socket.next().await["event"], "state");
        socket
    }

    /// Runs an action to its end and returns the summary.
    async fn run(&self, action: Value) -> Value {
        let mut socket = self.socket().await;
        let (status, body) = self.post("/actions", action).await;
        assert_eq!((status, &body), (StatusCode::ACCEPTED, &Value::Null));
        socket.until("run_ended").await
    }
}

struct Socket(WebSocketStream<MaybeTlsStream<TcpStream>>);

impl Socket {
    async fn next(&mut self) -> Value {
        loop {
            if let Message::Text(text) = self.0.next().await.expect("the connection stays open").unwrap() {
                return serde_json::from_str(&text).unwrap();
            }
        }
    }

    async fn until(&mut self, event: &str) -> Value {
        loop {
            let mut next = self.next().await;
            if next["event"] == event {
                return next["data"].take();
            }
        }
    }
}

fn assert_problem(answer: &(StatusCode, Value), status: StatusCode, code: &str) {
    assert_eq!((answer.0, answer.1["code"].as_str()), (status, Some(code)), "{}", answer.1);
    assert!(answer.1["message"].as_str().unwrap().ends_with('.'), "{}", answer.1);
}

#[tokio::test(start_paused = true)]
async fn a_solve_from_the_web_to_the_history() {
    let folder = tempfile::tempdir().unwrap();
    let site = Site::ready(folder.path(), scrambled("R U2 F'")).await;
    let mut socket = site.socket().await;
    let (status, _) = site.post("/actions", json!({"kind": "solve"})).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let (mut steps, mut stages) = (Vec::new(), Vec::new());
    let ended = loop {
        let next = socket.next().await;
        match next["event"].as_str().unwrap() {
            "step_done" => steps.push(next["data"]["step"].as_u64().unwrap()),
            "run" => stages.push(next["data"]["stage"].as_str().unwrap().to_string()),
            "run_ended" => break next["data"].clone(),
            _ => {}
        }
    };
    assert_eq!(steps, [1, 2, 3]);
    assert_eq!(stages, ["read", "plan", "turn", "check"]);
    assert_eq!((&ended["outcome"], &ended["turns"]), (&json!("done"), &json!(3)));

    let state = site.get("/state").await;
    assert_eq!(state["cube"], Cube::solved().to_string());
    assert_eq!((&state["run"], &state["mode"]["version"]), (&Value::Null, &json!("1.2.3")));
    assert_eq!(state["last_run"]["id"], ended["id"]);

    let detail = site.get(&format!("/runs/{}", ended["id"])).await;
    assert_eq!(detail["step_ms"].as_array().unwrap().len(), 3);
    assert_eq!(detail["settings"]["motion.profile"], "Careful");
    let mut pictures = Vec::new();
    for _ in 0..100 {
        pictures = site.get(&format!("/runs/{}", ended["id"])).await["pictures"].as_array().unwrap().clone();
        if pictures.len() == 8 {
            break;
        }
        wait(20).await;
    }
    assert_eq!(pictures.len(), 8);
    let url = format!("http://{}{}", site.address, pictures[0].as_str().unwrap());
    let picture = site.client.get(url).send().await.unwrap();
    assert_eq!(picture.headers()["content-type"], "image/jpeg");
    assert!(picture.bytes().await.unwrap().starts_with(&[0xFF, 0xD8]));
    for path in ["/runs/1/pictures/..%2f..%2fsirtwist.db", "/runs/1/pictures/9-top-long.jpg", "/runs/99"] {
        assert_problem(&site.send(Method::GET, path, None).await, StatusCode::NOT_FOUND, "not_found");
    }
}

#[tokio::test(start_paused = true)]
async fn every_action_works_through_the_api() {
    let folder = tempfile::tempdir().unwrap();
    let site = Site::ready(folder.path(), scrambled("L")).await;
    let truth = || site.rig.truth().cube.unwrap();
    let scramble = site.run(json!({"kind": "scramble"})).await;
    assert_eq!(scramble["action"]["cube"], truth().to_string());
    site.run(json!({"kind": "set_scramble", "text": "F R"})).await;
    assert_eq!(truth(), scrambled("F R"));
    site.run(json!({"kind": "set_state", "cube": scrambled("B2").to_string()})).await;
    assert_eq!(truth(), scrambled("B2"));
    let patterns = site.get("/patterns").await;
    site.run(json!({"kind": "pattern", "id": patterns[0]["id"]})).await;
    assert_eq!(patterns[0]["cube"], truth().to_string());
    site.run(json!({"kind": "solve"})).await;
    site.run(json!({"kind": "turns", "text": "D"})).await;
    assert_eq!(truth(), scrambled("D"));
    let endurance = site.run(json!({"kind": "endurance", "rounds": 1, "minutes": null})).await;
    assert_eq!(endurance["problem"]["code"], "heat_check");

    let runs = site.get("/runs").await;
    let kinds: Vec<_> =
        runs["runs"].as_array().unwrap().iter().map(|r| r["action"]["kind"].clone()).collect();
    let expected = [
        "solve",
        "scramble",
        "endurance",
        "turns",
        "solve",
        "pattern",
        "set_state",
        "set_scramble",
        "scramble",
    ];
    assert_eq!(kinds, expected);
    assert_eq!(runs["runs"][0]["part_of"], endurance["id"]);
}

#[tokio::test(start_paused = true)]
async fn solves_with_a_clock_and_races_go_through_the_api() {
    let folder = tempfile::tempdir().unwrap();
    let site = Site::ready(folder.path(), scrambled("R U")).await;
    let solve = site.run(json!({"kind": "solve_in", "total_ms": 9000})).await;
    assert!(solve["times"]["clock"]["ms"].as_u64().unwrap().abs_diff(9000) <= 2, "{solve}");
    let solves = site.get("/runs/statistics").await["solves"].clone();
    assert_eq!(solves, 0, "it's none of the machine's own times");

    let repeat = |scramble, turns| json!({"kind": "repeat", "name": "Ada", "scramble": scramble, "turns": turns, "total_ms": 5000, "pace": "real"});
    let (status, problem) = site.send(Method::POST, "/actions", Some(repeat("R U", "U' Q"))).await;
    assert_eq!(
        (status, &problem["code"], &problem["at"]),
        (StatusCode::UNPROCESSABLE_ENTITY, &json!("bad_notation"), &json!(3))
    );
    let plan = site.send(Method::POST, "/actions/preview", Some(repeat("R U", "x2 U' R'"))).await.1;
    assert_eq!((&plan["written"][0]["text"], &plan["written"][0]["steps"]), (&json!("x2"), &json!(0)));
    let done = site.run(repeat("R U", "U' R'")).await;
    assert_eq!((&done["outcome"], &done["action"]["name"]), (&json!("done"), &json!("Ada")));

    let before = site.get("/state").await["race"].clone();
    assert_eq!((&before["levels"][0]["ms"], &before["now"]), (&json!(60_000), &Value::Null));
    let mut socket = site.socket().await;
    let start = json!({"name": "Ada", "scramble": "R U", "ms": 5000});
    assert_eq!(site.send(Method::POST, "/race/beat", Some(start)).await.0, StatusCode::ACCEPTED);
    assert_eq!(socket.until("race").await["now"]["phase"], "scramble");
    let race = async |phase: &str| {
        for _ in 0..100 {
            let now = site.get("/state").await["race"]["now"].clone();
            if now["phase"] == phase {
                return now;
            }
            wait(50).await;
        }
        panic!("the race never got to {phase}");
    };
    race("ready").await;
    site.take_cube().await;
    let clock = async |running: bool, ms: Option<u32>| {
        let clock = json!({"running": running, "ms": ms});
        assert_eq!(site.send(Method::POST, "/race/clock", Some(clock)).await.0, StatusCode::NO_CONTENT);
    };
    clock(true, None).await;
    race("going").await;
    clock(false, None).await;
    site.time(4000);
    let now = race("done").await;
    assert_eq!((&now["result"]["won"], &now["rival_ms"]), (&json!(true), &json!(5000)));
    // The page's own clock hands in its time like any other.
    clock(false, Some(300_000)).await;
    assert_eq!(site.get("/times").await["times"][0]["source"], "page");
    assert_problem(&site.send(Method::POST, "/race/swapped", None).await, StatusCode::CONFLICT, "not_now");
}

#[tokio::test(start_paused = true)]
async fn sets_of_test_pictures_are_kept_and_sent() {
    let folder = tempfile::tempdir().unwrap();
    let site = Site::new(folder.path()).await;
    assert_eq!(site.get("/bench").await["sets"], json!([]));
    assert_problem(&site.send(Method::GET, "/bench/sets", None).await, StatusCode::NOT_FOUND, "not_found");

    let (status, seen) = site.post("/bench/sets", json!({ "label": "../My cube" })).await;
    assert_eq!(status, StatusCode::OK, "{seen}");
    let name = seen["saved"].as_str().unwrap();
    assert!(name.ends_with("-my-cube"), "{name}");
    // Without and with the lights, in this order.
    let log = site.rig.truth().light_log.clone();
    assert!(log.ends_with(&[false, true]), "{log:?}");
    let entries = std::fs::read_dir(folder.path().join("test-pictures").join(name)).unwrap();
    let mut files: Vec<String> = entries.map(|f| f.unwrap().file_name().into_string().unwrap()).collect();
    files.sort();
    assert_eq!(files.len(), 9, "{files:?}");
    assert_eq!((files[0].as_str(), files[4].as_str()), ("dark-lower-long.png", "info.json"));
    assert_eq!(site.get("/bench").await["sets"][0]["name"], name);

    let address = |path: &str| format!("http://{}/api/bench/sets{path}", site.address);
    for path in ["".to_string(), format!("/{name}")] {
        let answer = site.client.get(address(&path)).send().await.unwrap();
        assert_eq!(answer.headers()["content-type"], "application/zip");
        assert!(answer.bytes().await.unwrap().starts_with(b"PK"));
    }
    let other = site.send(Method::GET, "/bench/sets/..%2F..", None).await;
    assert_problem(&other, StatusCode::NOT_FOUND, "not_found");

    let (status, seen) = site.post("/bench/look", json!({})).await;
    assert_eq!((status, &seen["saved"]), (StatusCode::OK, &Value::Null));
    site.rig.camera(CameraId::Lower, false);
    wait(50).await;
    let answer = site.post("/bench/look", json!({})).await;
    assert_problem(&answer, StatusCode::SERVICE_UNAVAILABLE, "camera_missing");
}

#[tokio::test(start_paused = true)]
async fn stopping_and_pressing() {
    let folder = tempfile::tempdir().unwrap();
    let site = Site::ready(folder.path(), scrambled("R")).await;
    let mut socket = site.socket().await;
    let (status, _) = site.send(Method::POST, "/stop", None).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    site.rig.press(Press::Tap);
    assert_eq!(socket.until("run_ended").await["outcome"], "done");

    site.load(scrambled("R U")).await;
    site.rig.truth().troubles.push_back(Trouble::Pause(1));
    site.post("/actions", json!({"kind": "solve"})).await;
    let busy = site.post("/actions", json!({"kind": "solve"})).await;
    assert_problem(&busy, StatusCode::CONFLICT, "busy");
    socket.until("step_done").await;
    site.send(Method::POST, "/stop", None).await;
    let ended = socket.until("run_ended").await;
    assert_eq!((&ended["outcome"], &ended["problem"]["code"]), (&json!("stopped"), &json!("stopped")));
}

#[tokio::test(start_paused = true)]
async fn problems_have_a_sentence_and_a_fitting_status() {
    let folder = tempfile::tempdir().unwrap();
    let site = Site::new(folder.path()).await;
    wait(100).await;
    let open = site.post("/actions", json!({"kind": "solve"})).await;
    assert_problem(&open, StatusCode::CONFLICT, "lid_open");
    let mistake = site.post("/actions/preview", json!({"kind": "turns", "text": "R U Q"})).await;
    assert_problem(&mistake, StatusCode::UNPROCESSABLE_ENTITY, "bad_notation");
    assert_eq!(mistake.1["at"], 4);
    let short = site.post("/actions/preview", json!({"kind": "set_state", "cube": "UUU"})).await;
    assert_problem(&short, StatusCode::UNPROCESSABLE_ENTITY, "bad_cube");
    assert!(short.1.get("at").is_none());
    let unknown = site.post("/actions", json!({"kind": "explode"})).await;
    assert_problem(&unknown, StatusCode::BAD_REQUEST, "bad_request");
    let nowhere = site.send(Method::GET, "/nowhere", None).await;
    assert_problem(&nowhere, StatusCode::NOT_FOUND, "not_found");
    let wrong_method = site.send(Method::GET, "/stop", None).await;
    assert_problem(&wrong_method, StatusCode::METHOD_NOT_ALLOWED, "method_not_allowed");
    let no_camera = site.send(Method::GET, "/cameras/side/stream", None).await;
    assert_problem(&no_camera, StatusCode::NOT_FOUND, "not_found");
    let huge = site.post("/actions", json!({"kind": "turns", "text": "R".repeat(2 << 20)})).await;
    assert_problem(&huge, StatusCode::PAYLOAD_TOO_LARGE, "too_large");
    let not_live = site.send(Method::GET, "/ws", None).await;
    assert_problem(&not_live, StatusCode::BAD_REQUEST, "bad_request");
    site.rig.link(false);
    wait(100).await;
    let silent = site.post("/lights", json!({"seconds": 5})).await;
    assert_problem(&silent, StatusCode::SERVICE_UNAVAILABLE, "link_down");
}

#[tokio::test(start_paused = true)]
async fn other_websites_are_refused() {
    let folder = tempfile::tempdir().unwrap();
    let site = Site::new(folder.path()).await;
    let ask = |method: Method, path: &str, origin: &str| {
        let url = format!("http://{}{path}", site.address);
        site.client.request(method, url).header("origin", origin).send()
    };
    let own = format!("http://{}", site.address);
    assert_eq!(ask(Method::POST, "/api/stop", &own).await.unwrap().status(), StatusCode::NO_CONTENT);
    for origin in ["http://evil.example", "null", "http://127.0.0.1:1"] {
        for (method, path) in [(Method::POST, "/api/stop"), (Method::PUT, "/api/settings")] {
            let refused = ask(method, path, origin).await.unwrap();
            assert_eq!(refused.status(), StatusCode::FORBIDDEN);
            assert_eq!(refused.json::<Value>().await.unwrap()["code"], "wrong_origin");
        }
    }
    // Reading changes nothing, and the browser keeps the answer from the other website anyway.
    assert_eq!(ask(Method::GET, "/api/state", "http://evil.example").await.unwrap().status(), StatusCode::OK);

    let connect = |origin: String| {
        let mut request = format!("ws://{}/api/ws", site.address).into_client_request().unwrap();
        request.headers_mut().insert("origin", origin.parse().unwrap());
        connect_async(request)
    };
    assert!(connect(own).await.is_ok());
    let Err(SocketError::Http(refused)) = connect("http://evil.example".into()).await else {
        panic!("another website could listen")
    };
    assert_eq!(refused.status().as_u16(), 403);
}

#[tokio::test(start_paused = true)]
async fn history_survives_a_restart_and_a_power_cut() {
    let folder = tempfile::tempdir().unwrap();
    let site = Site::ready(folder.path(), scrambled("R U")).await;
    let first = site.run(json!({"kind": "solve"})).await;
    let (status, saved) = {
        let mut s = site.get("/settings").await;
        s["values"]["run.keep"] = json!(77);
        site.send(Method::PUT, "/settings", Some(s)).await
    };
    assert_eq!((status, &saved["version"]), (StatusCode::OK, &json!(2)));
    // The power goes in the middle of the second run.
    site.load(scrambled("R U")).await;
    site.rig.truth().troubles.push_back(Trouble::Pause(1));
    site.post("/actions", json!({"kind": "solve"})).await;
    wait(1500).await;
    site.server.abort();

    let site = Site::new(folder.path()).await;
    let runs = site.get("/runs").await["runs"].clone();
    assert_eq!(runs.as_array().unwrap().len(), 2);
    assert_eq!((&runs[0]["outcome"], &runs[0]["problem"]["code"]), (&json!("failed"), &json!("interrupted")));
    assert_eq!((&runs[1]["id"], &runs[1]["outcome"]), (&first["id"], &json!("done")));
    let state = site.get("/state").await;
    assert_eq!(state["settings"]["values"]["run.keep"], 77);
    assert_eq!(state["last_run"]["id"], runs[0]["id"]);
    assert!(state["calibration"]["steps"][5]["done_at"].is_i64());
    // The last pictures are still there, though this program hasn't taken any.
    for kind in ["short", "long", "merged"] {
        let url = format!("http://{}/api/cameras/top/last/{kind}", site.address);
        let picture = site.client.get(url).send().await.unwrap();
        assert_eq!(picture.status(), StatusCode::OK, "{kind}");
        assert!(picture.bytes().await.unwrap().starts_with(&[0xFF, 0xD8]));
    }
    // A run without details can still be opened, and the next one gets its own number.
    site.get(&format!("/runs/{}", runs[0]["id"])).await;
    site.load(scrambled("F")).await;
    let third = site.run(json!({"kind": "solve"})).await;
    assert_eq!(third["id"].as_i64(), Some(runs[0]["id"].as_i64().unwrap() + 1));
}

#[tokio::test(start_paused = true)]
async fn pictures_of_old_runs_are_deleted() {
    let folder = tempfile::tempdir().unwrap();
    let site = Site::ready(folder.path(), Cube::solved()).await;
    let mut settings = site.get("/settings").await;
    settings["values"]["run.keep"] = json!(10);
    site.send(Method::PUT, "/settings", Some(settings)).await;
    for _ in 0..13 {
        site.run(json!({"kind": "turns", "text": "R"})).await;
        wait(100).await;
    }
    let kept = || {
        let folders = std::fs::read_dir(folder.path().join("pictures")).unwrap();
        let mut runs: Vec<i64> =
            folders.map(|e| e.unwrap().file_name().to_str().unwrap().parse().unwrap()).collect();
        runs.sort_unstable();
        runs
    };
    // They are written and deleted on the side.
    for _ in 0..100 {
        if kept() == Vec::from_iter(4..=13) {
            break;
        }
        wait(50).await;
    }
    assert_eq!(kept(), Vec::from_iter(4..=13));
    let runs = site.get("/runs").await;
    assert_eq!(runs["runs"].as_array().unwrap().len(), 13);
    let old = site.get("/runs/1").await;
    assert_eq!((&old["pictures"], old["steps"].as_array().unwrap().len()), (&json!([]), 1));
}

#[tokio::test(start_paused = true)]
async fn history_has_pages_filters_and_statistics() {
    let folder = tempfile::tempdir().unwrap();
    let site = Site::new(folder.path()).await;
    let empty = site.get("/runs/statistics").await;
    assert_eq!((&empty["solves"], &empty["success_rate"]), (&json!(0), &Value::Null));
    for i in 0..6 {
        site.load(scrambled("R U")).await;
        if i == 2 {
            site.rig.truth().unclear.extend([vec![0], vec![0]]);
        }
        site.run(json!({"kind": "solve"})).await;
    }
    let page = site.get("/runs?limit=4").await;
    let ids = |page: &Value| -> Vec<i64> {
        page["runs"].as_array().unwrap().iter().map(|r| r["id"].as_i64().unwrap()).collect()
    };
    assert_eq!((ids(&page), &page["next"]), (vec![6, 5, 4, 3], &json!(3)));
    let rest = site.get("/runs?limit=4&before=3").await;
    assert_eq!((ids(&rest), &rest["next"]), (vec![2, 1], &Value::Null));
    assert_eq!(ids(&site.get("/runs?outcome=failed").await), [3]);
    let statistics = site.get("/runs/statistics").await;
    assert_eq!(statistics["solves"], 6);
    assert!((statistics["success_rate"].as_f64().unwrap() - 5.0 / 6.0).abs() < 1e-6);
    assert!(statistics["average_of_5_ms"].is_u64() && statistics["average_of_12_ms"].is_null());
    let bad = site.send(Method::GET, "/runs?limit=many", None).await;
    assert_problem(&bad, StatusCode::BAD_REQUEST, "bad_request");
}

impl Site {
    /// A mat's time that ends a minute from now by the clock of the rig, which stands still.
    fn time(&self, ms: u32) -> Time {
        self.store.add_time(&NewTime::new(TimeSource::Mat, self._machine.now() + 60_000, ms)).unwrap()
    }

    async fn take_cube(&self) {
        self.rig.open();
        self.rig.truth().cube = None;
        wait(1200).await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_time_has_its_scramble_only_if_the_cube_came_from_the_machine() {
    let folder = tempfile::tempdir().unwrap();
    let site = Site::ready(folder.path(), scrambled("L")).await;
    site.run(json!({"kind": "set_scramble", "text": "F R"})).await;
    wait(500).await;
    // It's still inside, so this was another cube.
    assert_eq!(site.time(20_000).scramble, None);
    site.take_cube().await;
    // This one began before the machine was opened.
    assert_eq!(site.time(70_000).scramble, None);
    assert_eq!(site.time(20_000).scramble.as_deref(), Some("F R"));
    assert_eq!(site.time(20_000).scramble, None);

    // Any goal has a scramble that leads to it.
    site.load(scrambled("R")).await;
    site.run(json!({"kind": "set_state", "cube": scrambled("B2").to_string()})).await;
    wait(500).await;
    site.take_cube().await;
    let scramble = site.time(20_000).scramble.unwrap();
    assert_eq!(scrambled(&scramble), scrambled("B2"));

    // Another cube went in and came out again.
    site.load(scrambled("R")).await;
    site.run(json!({"kind": "set_scramble", "text": "F R"})).await;
    wait(500).await;
    site.load(scrambled("U")).await;
    wait(2000).await;
    site.take_cube().await;
    assert_eq!(site.time(20_000).scramble, None);

    // A solved cube has none.
    site.load(scrambled("R")).await;
    site.run(json!({"kind": "solve"})).await;
    wait(500).await;
    site.take_cube().await;
    assert_eq!(site.time(20_000).scramble, None);
}

#[tokio::test(start_paused = true)]
async fn times_and_sessions_through_the_api() {
    let folder = tempfile::tempdir().unwrap();
    let site = Site::new(folder.path()).await;
    let mut socket = site.socket().await;
    let id = site.time(20_334).id;
    socket.until("times_changed").await;
    let all = site.get("/times?limit=10").await;
    assert_eq!((&all["solves"], &all["times"][0]["id"]), (&json!(1), &json!(id)));
    assert_eq!(site.get(&format!("/times/{id}")).await["ms"], 20_334);

    let path = format!("/times/{id}");
    assert_eq!(site.send(Method::DELETE, &path, None).await.0, StatusCode::NO_CONTENT);
    socket.until("times_changed").await;
    assert_eq!(site.get("/times").await["solves"], 0);
    assert_problem(&site.send(Method::GET, &path, None).await, StatusCode::NOT_FOUND, "not_found");
    let restored = site.send(Method::POST, &format!("{path}/restore"), None).await;
    assert_eq!(restored.0, StatusCode::NO_CONTENT);
    assert_eq!(site.get("/times").await["solves"], 1);
    assert_problem(&site.send(Method::DELETE, "/times/99", None).await, StatusCode::NOT_FOUND, "not_found");
    assert_eq!(site.get("/times/practice?case=PLL%20T").await, json!([]));

    let (_, new) = site.send(Method::POST, "/sessions", None).await;
    let all = site.get("/times").await;
    assert_eq!((&all["session"], &all["solves"]), (&new, &json!(0)));
    let path = format!("/sessions/{new}");
    let rename = |name: String| site.send(Method::PUT, &path, Some(json!({"name": name})));
    assert_eq!(rename(" One-handed ".into()).await.0, StatusCode::NO_CONTENT);
    assert_eq!(site.get("/times").await["sessions"][0]["name"], "One-handed");
    for name in ["  ".into(), "x".repeat(61)] {
        assert_problem(&rename(name).await, StatusCode::BAD_REQUEST, "bad_request");
    }
    assert_eq!(site.send(Method::POST, "/sessions/1/choose", None).await.0, StatusCode::NO_CONTENT);
    assert_eq!(site.get("/times").await["session"], 1);
    assert_eq!(site.send(Method::DELETE, &path, None).await.0, StatusCode::NO_CONTENT);
    assert_eq!(site.get("/times").await["sessions"].as_array().unwrap().len(), 1);
    let restored = site.send(Method::POST, &format!("{path}/restore"), None).await;
    assert_eq!(restored.0, StatusCode::NO_CONTENT);
    assert_eq!(site.get("/times").await["session"], new);
    let nowhere = site.send(Method::POST, "/sessions/99/choose", None).await;
    assert_problem(&nowhere, StatusCode::NOT_FOUND, "not_found");
}

#[tokio::test(start_paused = true)]
async fn a_time_can_be_typed_in() {
    let folder = tempfile::tempdir().unwrap();
    let site = Site::new(folder.path()).await;
    let (status, time) = site.post("/times", json!({"ms": 62_450, "scramble": "  R  U2 F' "})).await;
    assert_eq!((status, &time["source"]), (StatusCode::OK, &json!("typed")));
    assert_eq!((&time["ms"], &time["scramble"]), (&json!(62_450), &json!("R U2 F'")));
    let (_, bare) = site.post("/times", json!({"ms": 900, "scramble": " "})).await;
    assert_eq!(bare["scramble"], Value::Null);
    let wrong = site.post("/times", json!({"ms": 900, "scramble": "R Q"})).await;
    assert_problem(&wrong, StatusCode::UNPROCESSABLE_ENTITY, "bad_notation");
    assert!(wrong.1["at"].is_u64());
    for ms in [0, 3_600_001] {
        let wrong = site.post("/times", json!({"ms": ms, "scramble": null})).await;
        assert_problem(&wrong, StatusCode::BAD_REQUEST, "bad_request");
    }
    assert_eq!(site.get("/times").await["solves"], 2);
}

/// Made up, like every solve in these tests.
fn own_solve() -> Value {
    json!({"player": "Made-up Molly", "ms": 21_700, "scramble": "R U2 F'", "turns": "F U2 R' y", "turns_by": "Max"})
}

#[tokio::test(start_paused = true)]
async fn famous_and_own_solves_through_the_api() {
    let folder = tempfile::tempdir().unwrap();
    let site = Site::with_panel(folder.path()).await;
    let mut socket = site.socket().await;
    let library = site.get("/famous").await;
    let famous = library["solves"].as_array().unwrap().len();
    assert!(famous >= 30);
    assert!(library["notice"].as_str().unwrap().contains("World Cube"));
    let first = library["solves"][0]["id"].as_str().unwrap();
    assert_eq!(site.get(&format!("/famous/{first}")).await["summary"], library["solves"][0]);

    let (status, check) =
        site.post("/famous/check", json!({"ms": null, "scramble": "R U2 F'", "turns": "F U2"})).await;
    assert_eq!((status, &check["solved"]), (StatusCode::OK, &json!(false)));
    assert_eq!(check["message"], "Not solved: 8 pieces are wrong at the end. A turn may be missing.");
    let mut wrong = own_solve();
    wrong["turns"] = json!("F");
    assert_problem(&site.post("/famous", wrong).await, StatusCode::UNPROCESSABLE_ENTITY, "bad_solve");

    let (status, id) = site.post("/famous", own_solve()).await;
    assert_eq!(status, StatusCode::OK, "{id}");
    socket.until("famous_changed").await;
    let path = format!("/famous/{}", id.as_str().unwrap());
    let one = site.get(&path).await;
    assert_eq!((&one["summary"]["source"], &one["turns_by"]), (&json!("own"), &json!("Max")));
    assert_eq!(site.send(Method::DELETE, &path, None).await.0, StatusCode::NO_CONTENT);
    assert_eq!(site.get("/famous").await["solves"].as_array().unwrap().len(), famous);
    let gone = site.send(Method::GET, &path, None).await;
    assert_problem(&gone, StatusCode::NOT_FOUND, "not_found");
    assert_eq!(site.post(&format!("{path}/restore"), Value::Null).await.0, StatusCode::NO_CONTENT);
    assert_eq!(site.get(&path).await, one);
    let theirs = site.send(Method::DELETE, &format!("/famous/{first}"), None).await;
    assert_problem(&theirs, StatusCode::NOT_FOUND, "not_found");

    assert_eq!(site.post("/mock/famous", Value::Null).await.0, StatusCode::NO_CONTENT);
    assert_eq!(site.get("/famous").await["new"], 1);
}

#[tokio::test(start_paused = true)]
async fn own_solves_are_in_the_backup() {
    let folder = tempfile::tempdir().unwrap();
    let site = Site::new(folder.path()).await;
    assert_eq!(site.post("/mock/famous", Value::Null).await.0, StatusCode::NOT_FOUND);
    let without = site.get("/system/backup").await;
    site.post("/famous", own_solve()).await;
    let backup = site.get("/system/backup").await;

    let other = tempfile::tempdir().unwrap();
    let site = Site::new(other.path()).await;
    let own = async || {
        let solves = site.get("/famous").await["solves"].as_array().unwrap().clone();
        solves.into_iter().filter(|s| s["source"] == "own").map(|s| s["player"].clone()).collect::<Vec<_>>()
    };
    assert!(own().await.is_empty());
    assert_eq!(site.post("/system/backup", backup).await.0, StatusCode::OK);
    assert_eq!(own().await, ["Made-up Molly"]);
    // One from before there were any takes nothing away.
    assert_eq!(site.post("/system/backup", without).await.0, StatusCode::OK);
    assert_eq!(own().await, ["Made-up Molly"]);
}

#[tokio::test(start_paused = true)]
async fn settings_through_the_api() {
    let folder = tempfile::tempdir().unwrap();
    let site = Site::new(folder.path()).await;
    let mut socket = site.socket().await;
    let old = site.get("/settings").await;
    let put = |s: Value| site.send(Method::PUT, "/settings", Some(s));
    let mut new = old.clone();
    new["values"]["solver.budget_ms"] = json!(5);
    assert_problem(&put(new.clone()).await, StatusCode::UNPROCESSABLE_ENTITY, "invalid_setting");
    new["values"]["solver.budget_ms"] = json!(500);
    assert_eq!(put(new.clone()).await.0, StatusCode::OK);
    assert_eq!(socket.until("settings").await["version"], 2);
    assert_problem(&put(new).await, StatusCode::CONFLICT, "settings_changed");
    let versions = site.get("/settings/versions").await;
    assert_eq!((&versions[0]["version"], &versions[0]["changed"]), (&json!(2), &json!(["solver.budget_ms"])));
    let (status, restored) = site.send(Method::POST, "/settings/versions/1/restore", None).await;
    assert_eq!((status, &restored["version"]), (StatusCode::OK, &json!(3)));
    assert_eq!(restored["values"], old["values"]);
    let missing = site.send(Method::POST, "/settings/versions/9/restore", None).await;
    assert_problem(&missing, StatusCode::NOT_FOUND, "not_found");
    let schema = site.get("/settings/schema").await;
    assert!(schema.as_array().unwrap().iter().any(|d| d["key"] == "profile.speed"));
}

#[tokio::test(start_paused = true)]
async fn calibration_through_the_api() {
    let folder = tempfile::tempdir().unwrap();
    let site = Site::new(folder.path()).await;
    let mut socket = site.socket().await;
    let (status, _) = site.send(Method::POST, "/calibration/cutoffs/start", None).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    let session = socket.until("calibration").await;
    assert_eq!(session["active"]["step"], "cutoffs");
    let again = site.send(Method::POST, "/calibration/colors/start", None).await;
    assert_problem(&again, StatusCode::CONFLICT, "busy");
    let (status, _) = site.post("/calibration/cutoffs/input", json!({"kind": "cancel"})).await;
    assert_eq!(status, StatusCode::ACCEPTED);
    while !socket.until("calibration").await["active"].is_null() {}
    let late = site.post("/calibration/cutoffs/input", json!({"kind": "cancel"})).await;
    assert_problem(&late, StatusCode::CONFLICT, "no_session");
    assert_eq!(site.get("/calibration").await["steps"].as_array().unwrap().len(), 6);
    assert_eq!(site.get("/calibration/speed").await["step"], "speed");
    let wrong = site.send(Method::POST, "/calibration/taste/start", None).await;
    assert_problem(&wrong, StatusCode::NOT_FOUND, "not_found");
}

#[tokio::test(start_paused = true)]
async fn cameras_and_corrections() {
    let folder = tempfile::tempdir().unwrap();
    let site = Site::ready(folder.path(), scrambled("R")).await;
    let early = site.send(Method::GET, "/cameras/top/last/long", None).await;
    assert_problem(&early, StatusCode::NOT_FOUND, "not_found");
    site.rig.truth().unclear.push_back(vec![9]);
    let (status, reading) = site.send(Method::POST, "/read", None).await;
    assert_eq!((status, &reading["cube"]), (StatusCode::OK, &Value::Null));
    assert_eq!(reading["problem"]["code"], "unsure");
    let right = json!([{"index": 9, "color": scrambled("R").0[9]}]);
    let (_, corrected) = site.send(Method::PUT, "/reading/stickers", Some(right)).await;
    assert_eq!(corrected["cube"], scrambled("R").to_string());
    assert_eq!(site.get("/state").await["orientation"], json!({"up": "U", "front": "F"}));
    for kind in ["short", "long", "merged"] {
        let url = format!("http://{}/api/cameras/lower/last/{kind}?t=1", site.address);
        let picture = site.client.get(url).send().await.unwrap();
        assert_eq!(picture.headers()["content-type"], "image/jpeg");
    }

    site.rig.show(CameraId::Top, b"first");
    let url = format!("http://{}/api/cameras/top/stream", site.address);
    let mut live = site.client.get(&url).send().await.unwrap();
    let kind = live.headers()["content-type"].to_str().unwrap().to_string();
    assert_eq!(kind, "multipart/x-mixed-replace; boundary=picture");
    let part = live.chunk().await.unwrap().unwrap();
    let expected =
        b"--picture\r\nContent-Type: image/jpeg\r\nContent-Length: 5\r\n\r\nfirst\r\n--picture\r\n";
    assert_eq!(&part[..], expected);
    site.rig.show(CameraId::Top, b"second");
    let part = live.chunk().await.unwrap().unwrap();
    assert!(part.starts_with(b"Content-Type") && part.ends_with(b"second\r\n--picture\r\n"));
    site.rig.camera(CameraId::Top, false);
    wait(60).await;
    let gone = site.send(Method::GET, "/cameras/top/stream", None).await;
    assert_problem(&gone, StatusCode::SERVICE_UNAVAILABLE, "camera_missing");
    assert_eq!(site.post("/lights", json!({"seconds": 30})).await.0, StatusCode::NO_CONTENT);
    wait(60).await;
    assert!(site.rig.truth().lit);
}

#[tokio::test(start_paused = true)]
async fn system_orders_are_refused_on_a_mock_and_while_running() {
    let folder = tempfile::tempdir().unwrap();
    let site = Site::ready(folder.path(), scrambled("R U")).await;
    for order in ["restart", "reboot", "shutdown", "flash"] {
        let refused = site.send(Method::POST, &format!("/system/{order}"), None).await;
        assert_problem(&refused, StatusCode::CONFLICT, "mock_only");
    }
    let unknown = site.send(Method::POST, "/system/explode", None).await;
    assert_problem(&unknown, StatusCode::NOT_FOUND, "not_found");
    assert_eq!(site.send(Method::GET, "/mock", None).await.0, StatusCode::NOT_FOUND);

    let folder = tempfile::tempdir().unwrap();
    let orders = Arc::new(Orders::default());
    let site = Site::with(folder.path(), orders.clone(), None, None).await;
    site.load(scrambled("R U")).await;
    assert_eq!(site.send(Method::POST, "/system/restart", None).await.0, StatusCode::ACCEPTED);
    site.rig.truth().troubles.push_back(Trouble::Pause(0));
    site.post("/actions", json!({"kind": "solve"})).await;
    wait(100).await;
    let busy = site.send(Method::POST, "/system/reboot", None).await;
    assert_problem(&busy, StatusCode::CONFLICT, "busy");
    assert_eq!(*orders.0.lock().unwrap(), [Order::Restart]);
}

#[tokio::test(start_paused = true)]
async fn system_page_downloads_and_restore() {
    let folder = tempfile::tempdir().unwrap();
    let site = Site::ready(folder.path(), scrambled("R U")).await;
    let system = site.get("/system").await;
    assert_eq!((&system["firmware"], &system["firmware_matches"]), (&json!("fake"), &json!(true)));
    assert!(system["free_bytes"].as_u64().unwrap() > 0);
    assert!(site.get("/system/log").await.is_array());
    wait(2000).await;
    let port = |jack, path| {
        let why = "No such file or directory (os error 2)";
        json!({"name": format!("Mat {jack}"), "trouble": format!("{path} can't be opened: {why}")})
    };
    let radio = json!({"name": "Bluetooth", "trouble": "there is no Bluetooth"});
    let receivers = &site.get("/system").await["receivers"];
    assert_eq!(*receivers, json!([port(1, "/no/such/port"), port(2, "/no/such/other"), radio]));

    let backup = site.get("/system/backup").await;
    let mut changed = site.get("/settings").await;
    changed["values"]["button.hold_ms"] = json!(700);
    site.send(Method::PUT, "/settings", Some(changed)).await;
    let mut other = backup.clone();
    other["machine"] = json!("mock motors and mock cameras");
    assert_problem(&site.post("/system/backup", other).await, StatusCode::CONFLICT, "wrong_backup");
    assert_eq!(site.post("/system/backup", backup).await.0, StatusCode::OK);
    assert_eq!(site.get("/settings").await["values"]["button.hold_ms"], 1000);
    let nonsense = site.post("/system/backup", json!({"settings": 1})).await;
    assert_problem(&nonsense, StatusCode::BAD_REQUEST, "bad_request");

    site.run(json!({"kind": "solve"})).await;
    let url = format!("http://{}/api/system/report", site.address);
    let report = site.client.get(url).send().await.unwrap();
    assert!(report.headers()["content-disposition"].to_str().unwrap().contains("sirtwist-report.zip"));
    let bytes = report.bytes().await.unwrap();
    let zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let names: Vec<String> = zip.file_names().map(|n| n.unwrap().to_string()).collect();
    for name in ["state.json", "system.json", "backup.json", "log.txt", "runs/1.json"] {
        assert!(names.iter().any(|n| n == name), "{name} is missing from {names:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn the_mock_panel_works_and_shows_in_the_state() {
    let folder = tempfile::tempdir().unwrap();
    let site = Site::with_panel(folder.path()).await;
    let mut socket = site.socket().await;
    assert_eq!(site.get("/state").await["mock"]["lid_closed"], false);
    let (status, _) = site.post("/mock/actions", json!({"kind": "lid", "closed": true})).await;
    assert_eq!(status, StatusCode::NO_CONTENT);
    assert_eq!(socket.until("mock").await["lid_closed"], true);
    assert_eq!(site.get("/mock").await["lid_closed"], true);
    assert_eq!(site.get("/mock/scenarios").await[0]["id"], "first");
}

#[tokio::test(start_paused = true)]
async fn a_mat_shows_on_every_open_page() {
    let folder = tempfile::tempdir().unwrap();
    let site = Site::new(folder.path()).await;
    let mut socket = site.socket().await;
    assert_eq!(site.get("/state").await["mats"], json!([]));
    site.mat.act(&MockMatAction::Plug { plugged: true });
    let reset = json!([{"jack": 3, "phase": "reset", "ms": 0, "thousandths": true}]);
    assert_eq!(socket.until("mats").await, reset);
    assert_eq!(site.get("/state").await["mats"], reset);

    site.mat.act(&MockMatAction::Touch { hands: [true; 2] });
    wait(1000).await;
    site.mat.act(&MockMatAction::Touch { hands: [false; 2] });
    let running = socket.until("mats").await;
    assert_eq!(running[0]["phase"], "running");
    wait(3000).await;
    site.mat.act(&MockMatAction::Touch { hands: [true; 2] });
    let stopped = loop {
        let mats = socket.until("mats").await;
        if mats[0]["phase"] == "stopped" {
            break mats;
        }
    };
    let ms = site.mat.look().ms;
    assert_eq!(stopped[0]["ms"], ms);
    socket.until("times_changed").await;
    let times = site.store.times(10).unwrap().times;
    assert_eq!(times.len(), 1);
    assert_eq!((times[0].ms, times[0].source), (ms, TimeSource::Mat));

    site.mat.act(&MockMatAction::Plug { plugged: false });
    assert_eq!(socket.until("mats").await, json!([]));
}

type Wire = WebSocketStream<MaybeTlsStream<TcpStream>>;

async fn plug_in(site: &Site, origin: Option<&str>) -> Result<Wire, SocketError> {
    let mut request = format!("ws://{}/api/mock/screen", site.address).into_client_request().unwrap();
    if let Some(origin) = origin {
        request.headers_mut().insert("origin", origin.parse().unwrap());
    }
    connect_async(request).await.map(|(socket, _)| socket)
}

async fn say(wire: &mut Wire, seq: u16, message: FromScreen) {
    let bytes = encode(seq, &message).unwrap().to_vec();
    // The bytes of a message may come in any portions.
    let (first, second) = bytes.split_at(bytes.len() / 2);
    for part in [first, second] {
        wire.send(Message::Binary(part.to_vec().into())).await.unwrap();
    }
}

async fn hear(wire: &mut Wire, decoder: &mut Decoder, fits: impl Fn(&ToScreen) -> bool) -> ToScreen {
    loop {
        let Message::Binary(bytes) = wire.next().await.expect("still plugged in").unwrap() else { continue };
        // Whatever follows in the same portion is dropped, which a screen has to bear anyway.
        let mut messages = bytes.iter().filter_map(|b| decoder.push::<ToScreen>(*b));
        if let Some(found) = messages.find_map(|m| m.ok().map(|f| f.message).filter(&fits)) {
            return found;
        }
    }
}

async fn introduce(wire: &mut Wire, decoder: &mut Decoder) {
    let version = "web".try_into().unwrap();
    say(wire, 1, FromScreen::Hello { protocol: PROTOCOL_VERSION, version, chip: 0 }).await;
    hear(wire, decoder, |m| matches!(m, ToScreen::View(_))).await;
}

#[tokio::test(start_paused = true)]
async fn the_mock_screen_speaks_over_a_socket() {
    let folder = tempfile::tempdir().unwrap();
    let site = Site::with_panel(folder.path()).await;
    site.load(scrambled("R U")).await;
    assert_eq!(site.get("/state").await["mode"]["mock_screen"], true);
    assert_eq!(site.get("/system").await["screen"], Value::Null);

    let (mut wire, mut decoder) = (plug_in(&site, None).await.unwrap(), Decoder::new());
    introduce(&mut wire, &mut decoder).await;
    let screen = &site.get("/system").await["screen"];
    assert_eq!((&screen["version"], &screen["matches"]), (&json!("web"), &json!(true)));

    say(&mut wire, 2, FromScreen::Choose(Choice::Solve)).await;
    let answer = hear(&mut wire, &mut decoder, |m| matches!(m, ToScreen::Answer { .. })).await;
    assert_eq!(answer, ToScreen::Answer { to: 2, refused: None });
    assert_eq!(site.get("/state").await["run"]["action"]["kind"], "solve");

    // Another one takes over, and the first is told why.
    let mut second = plug_in(&site, None).await.unwrap();
    let close = loop {
        match wire.next().await.unwrap().unwrap() {
            Message::Close(frame) => break frame.unwrap(),
            _ => continue,
        }
    };
    assert_eq!(u16::from(close.code), 4000);
    introduce(&mut second, &mut Decoder::new()).await;

    drop(second);
    wait(1000).await;
    assert_eq!(site.get("/system").await["screen"], Value::Null);
}

#[tokio::test(start_paused = true)]
async fn the_mock_screen_is_only_for_the_own_page_and_the_mock() {
    let folder = tempfile::tempdir().unwrap();
    let site = Site::with_panel(folder.path()).await;
    let refused = |answer: Result<Wire, SocketError>| match answer {
        Err(SocketError::Http(refused)) => refused.status().as_u16(),
        other => panic!("{other:?}"),
    };
    assert_eq!(refused(plug_in(&site, Some("http://evil.example")).await), 403);
    assert!(plug_in(&site, Some(&format!("http://{}", site.address))).await.is_ok());

    let folder = tempfile::tempdir().unwrap();
    let real = Site::new(folder.path()).await;
    assert_eq!(refused(plug_in(&real, None).await), 404);
}

#[tokio::test(start_paused = true)]
async fn page_addresses_give_the_page_with_or_without_a_build() {
    let folder = tempfile::tempdir().unwrap();
    let site = Site::new(folder.path()).await;
    for path in ["/", "/history", "/history/12"] {
        let page = site.client.get(format!("http://{}{path}", site.address)).send().await.unwrap();
        assert_eq!(page.status(), StatusCode::OK);
        assert!(page.headers()["content-type"].to_str().unwrap().starts_with("text/html"));
    }
    let missing = site.client.get(format!("http://{}/assets/none.js", site.address)).send().await.unwrap();
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);
}

#[tokio::test(start_paused = true)]
async fn the_choice_of_cases_is_kept_and_a_picked_cube_can_be_sent_back() {
    let folder = tempfile::tempdir().unwrap();
    let site = Site::new(folder.path()).await;
    let all = site.get("/practice").await;
    let count = |set: &str| all[set].as_array().unwrap().len();
    assert_eq!((count("pll"), count("oll"), count("f2l")), (21, 57, 41));
    assert_eq!((&all["choice"]["set"], &all["choice"]["color"]), (&json!("pll"), &json!("U")));

    let wanted = json!({ "set": "oll", "pll": ["T", "none"], "oll": ["21"], "f2l": [], "color": null });
    let mut socket = site.socket().await;
    let (status, kept) = site.send(Method::PUT, "/practice/choice", Some(wanted)).await;
    socket.until("practice_changed").await;
    assert_eq!((status, &kept["pll"]), (StatusCode::OK, &json!(["T"])));
    drop(site);
    let site = Site::new(folder.path()).await;
    assert_eq!(site.get("/practice").await["choice"], kept);

    let action = |cases: Value| json!({ "kind": "practice", "set": "pll", "cases": cases, "color": "F" });
    let (_, plan) = site.post("/actions/preview", action(json!(["T"]))).await;
    let handover = &plan["action"]["handover"];
    assert_eq!((&handover["case"], &handover["hold"]["up"]), (&json!("PLL T"), &json!("B")));
    assert_eq!(handover["cube"], plan["goal"]);
    let (_, again) = site.post("/actions/preview", plan["action"].clone()).await;
    assert_eq!(again["goal"], plan["goal"]);
    let (status, problem) = site.post("/actions/preview", action(json!(["21"]))).await;
    assert_eq!((status, &problem["code"]), (StatusCode::NOT_FOUND, &json!("not_found")));
}

#[tokio::test(start_paused = true)]
async fn practice_is_timed_by_its_case() {
    let folder = tempfile::tempdir().unwrap();
    let site = Site::ready(folder.path(), scrambled("F2 L2 R2")).await;
    // As the page sends it back after a preview.
    let handover =
        json!({"case": "PLL T", "cube": scrambled("R U").to_string(), "hold": {"up": "D", "front": "F"}});
    let practice = json!({"kind": "practice", "set": "pll", "color": "U", "handover": handover});
    for (action, case) in [
        (practice, "PLL T"),
        (json!({"kind": "solve_up_to", "stage": "cross", "color": "U"}), "After the cross"),
    ] {
        let run = site.run(action).await;
        assert_eq!(run["outcome"], "done", "{run}");
        wait(500).await;
        site.take_cube().await;
        let time = site.time(2000);
        assert_eq!(time.case.as_deref(), Some(case));
        // The scramble leads to the very cube.
        assert_eq!(run["action"]["handover"]["cube"], scrambled(&time.scramble.unwrap()).to_string());
        site.load(scrambled("F2 L2 R2")).await;
    }
    let all = site.get("/times").await;
    let cases: Vec<_> = all["practice"].as_array().unwrap().iter().map(|p| p["case"].clone()).collect();
    assert_eq!((&all["solves"], cases), (&json!(0), vec![json!("After the cross"), json!("PLL T")]));
}

#[tokio::test(start_paused = true)]
async fn smart_cubes_are_part_of_the_state_and_unknown_ones_are_refused() {
    let folder = tempfile::tempdir().unwrap();
    let site = Site::new(folder.path()).await;
    let cubes = site.get("/state").await["smart_cubes"].clone();
    assert_eq!(cubes, json!({ "radio": false, "connected": [], "known": [], "nearby": [] }));
    for order in ["take", "forget", "solved"] {
        let (status, body) = site.post(&format!("/smart-cubes/C0:00:00:00:00:01/{order}"), json!(null)).await;
        assert_eq!((status, &body["code"]), (StatusCode::NOT_FOUND, &json!("not_found")), "{order}");
    }
    let (status, _) = site.post("/smart-cubes/somewhere/take", json!(null)).await;
    assert!(status.is_client_error());
}

fn wifi(away: bool) -> (Arc<MockAir>, Keeper) {
    let world = SharedWorld::new(World::default());
    let air = Arc::new(MockAir::new(world.clone()));
    world.lock().away = away;
    (air.clone(), Keeper::start(air, Times::default()))
}

#[tokio::test(start_paused = true)]
async fn joining_a_wifi_from_the_page() {
    let folder = tempfile::tempdir().unwrap();
    let (_, keeper) = wifi(false);
    let site = Site::with(folder.path(), Arc::new(NoControl), None, Some(keeper)).await;
    wait(3000).await;
    let now = site.get("/wifi").await;
    assert_eq!(now["now"], json!({"kind": "joined", "name": "Twist Home", "strength": 88}));
    assert_eq!((&now["url"], &now["ip"]), (&json!("http://127.0.0.1"), &json!("192.168.1.23")));
    assert_eq!(now["known"], json!(["Twist Home", "Grandma"]));

    let short = json!({"name": "Neighbor's Wi-Fi", "password": "short"});
    assert_problem(&site.post("/wifi/join", short).await, StatusCode::UNPROCESSABLE_ENTITY, "invalid_wifi");
    let wish = json!({"name": "Neighbor's Wi-Fi", "password": PASSWORD});
    assert_eq!(site.post("/wifi/join", wish.clone()).await.0, StatusCode::ACCEPTED);
    wait(200).await;
    assert_eq!(site.get("/wifi").await["now"], json!({"kind": "joining", "name": "Neighbor's Wi-Fi"}));
    assert_problem(&site.post("/wifi/join", wish).await, StatusCode::CONFLICT, "busy");
    wait(5000).await;
    assert_eq!(site.get("/wifi").await["now"]["name"], "Neighbor's Wi-Fi");

    let forget = |name: &str| json!({"name": name});
    let answer = site.post("/wifi/forget", forget("Neighbor's Wi-Fi")).await;
    assert_problem(&answer, StatusCode::CONFLICT, "wifi_in_use");
    assert_eq!(site.post("/wifi/forget", forget("Grandma")).await.0, StatusCode::NO_CONTENT);
    assert_eq!(site.get("/wifi").await["known"], json!(["Neighbor's Wi-Fi", "Twist Home"]));

    assert_eq!(site.post("/wifi/own", Value::Null).await.0, StatusCode::ACCEPTED);
    wait(5000).await;
    let now = site.get("/wifi").await;
    assert_eq!((&now["now"], &now["own"]["chosen"]), (&json!({"kind": "own"}), &json!(true)));
}

#[tokio::test(start_paused = true)]
async fn wifi_passwords_go_nowhere() {
    let folder = tempfile::tempdir().unwrap();
    let (air, keeper) = wifi(true);
    let site = Site::with(folder.path(), Arc::new(NoControl), None, Some(keeper)).await;
    // Down to the finest level, which hardly anybody ever switches on.
    let _guard = tracing_subscriber::registry().with(site.logs.clone()).set_default();
    wait(70_000).await;
    let mut said = String::new();
    for body in [
        json!({"name": "Cube Shop", "password": "wrong-secret"}),
        json!({"name": "Cube Shop", "password": 11_223_344_556_677_u64}),
        json!({"name": "Cube Shop", "password": ["odd-secret"]}),
        json!({"name": "Cube Shop", "password": PASSWORD}),
    ] {
        said += &site.post("/wifi/join", body).await.1.to_string();
        wait(200).await;
        said += &site.get("/wifi").await.to_string();
        wait(10_000).await;
        said += &site.get("/wifi").await.to_string();
    }
    assert_eq!(site.get("/wifi").await["now"]["name"], "Cube Shop");
    // Only that of its own network is there to be shown, and only here.
    let own = air.card().own_password.expect("it had a network of its own");
    assert_eq!(site.get("/wifi").await["own"]["password"], own);
    assert!(site.get("/wifi").await["own"]["code"].as_str().unwrap().contains(&own));
    said = said.replace(&own, "");
    said += &serde_json::to_string(&site.logs.recent()).unwrap();
    for path in ["/state", "/system", "/system/log", "/runs"] {
        said += &site.get(path).await.to_string();
    }
    for path in ["/system/report", "/system/backup"] {
        // The zip file isn't compressed.
        let answer = site.client.get(format!("http://{}/api{path}", site.address)).send().await.unwrap();
        said += &String::from_utf8_lossy(&answer.bytes().await.unwrap());
    }
    assert!(
        said.contains("Going back") && said.contains("wifi_password"),
        "the test looks at the wrong things"
    );
    for secret in ["wrong-secret", "11223344556677", "odd-secret", PASSWORD, &own] {
        assert!(!said.contains(secret), "{secret} got out");
    }
}

#[tokio::test(start_paused = true)]
async fn phones_in_its_own_network_are_led_to_the_wifi_page() {
    let folder = tempfile::tempdir().unwrap();
    let (air, keeper) = wifi(true);
    air.own_ip([10, 42, 0, 1].into());
    let site = Site::with(folder.path(), Arc::new(NoControl), None, Some(keeper)).await;
    let client = reqwest::Client::builder().redirect(reqwest::redirect::Policy::none()).build().unwrap();
    let ask = async |host: &str, path: &str| {
        let request = client.get(format!("http://{}{path}", site.address)).header("host", host);
        let answer = request.send().await.unwrap();
        let to = answer.headers().get("location").map(|l| l.to_str().unwrap().to_string());
        (answer.status(), to)
    };
    // Nobody is led anywhere before the network is open.
    assert_eq!(ask("captive.apple.com", "/api/patterns").await, (StatusCode::OK, None));
    wait(70_000).await;
    let way = Some("http://10.42.0.1/#/wifi".to_string());
    for (host, path) in
        [("captive.apple.com", "/hotspot-detect.html"), ("connectivitycheck.gstatic.com", "/generate_204")]
    {
        assert_eq!(ask(host, path).await, (StatusCode::FOUND, way.clone()));
    }
    for host in ["10.42.0.1", "sirtwist.local"] {
        assert_eq!(ask(host, "/api/wifi").await, (StatusCode::OK, None));
    }
}

#[tokio::test(start_paused = true)]
async fn a_computer_whose_wifi_is_none_of_its_business() {
    let folder = tempfile::tempdir().unwrap();
    let site = Site::new(folder.path()).await;
    assert_problem(&site.send(Method::GET, "/wifi", None).await, StatusCode::NOT_FOUND, "not_found");
    let answer = site.post("/wifi/join", json!({"name": "Shop", "password": "12345678"})).await;
    assert_problem(&answer, StatusCode::NOT_FOUND, "not_found");
}

#[tokio::test]
async fn a_smart_cubes_solve_is_repeated_and_puppet_needs_a_cube() {
    let folder = tempfile::tempdir().unwrap();
    let site = Site::ready(folder.path(), scrambled("R U")).await;
    let watch = async |id: i64| site.post(&format!("/times/{id}/watch"), json!({"pace": "double"})).await;
    assert_problem(&watch(99).await, StatusCode::NOT_FOUND, "not_found");
    // A mat knows nothing of turns.
    let id = site.time(20_334).id;
    assert_problem(&watch(id).await, StatusCode::UNPROCESSABLE_ENTITY, "no_turns");
    assert_problem(&site.send(Method::POST, "/puppet", None).await, StatusCode::CONFLICT, "no_smart_cube");
    // Quarter turns, as a smart cube tells them.
    let turns =
        [("U'", 0), ("R", 700), ("R", 900)].map(|(turn, ms)| twist_api::TimedTurn { turn: turn.into(), ms });
    let new = NewTime {
        scramble: Some("R2 U".into()),
        turns: turns.into(),
        ..NewTime::new(TimeSource::Typed, 9_000_000, 900)
    };
    let id = site.store.add_time(&new).unwrap().id;
    let mut socket = site.socket().await;
    assert_eq!(watch(id).await.0, StatusCode::ACCEPTED);
    let action = socket.until("run").await["action"].clone();
    assert_eq!((&action["turns"], &action["done_ms"]), (&json!("U' R2"), &json!([0, 900])));
}
