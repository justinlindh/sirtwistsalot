//! The routes of the web page's API.

use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::extract::{DefaultBodyLimit, State as Shared};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Json, Response};
use axum::routing::{get, post, put};
use serde::Deserialize;
use twist_api::{
    Action, BeatStart, Calibration, CalibrationInput, CalibrationStatus, CalibrationStep, CameraId,
    DuelClock, DuelStart, FamousSolve, Library, LogLine, MockAction, MockScenario, MockState, Outcome,
    PageClock, Pattern, Plan, Play, PlayTimes, Problem, RaceStart, Reading, RunDetail, RunPage, SettingDef,
    Settings, SettingsVersion, SolveCheck, State, Statistics, StickerCorrection, SystemInfo, Time,
    TimeSource, TimeSummary, TimesOverview, Watch,
};
use twist_machine::problem::{busy, internal, problem};
use twist_smartcube::Address;

use crate::answer::{Answer, Asked, At, Body, Refusal, blocking};
use crate::famous::Typed;
use crate::hands::ClockId;
use crate::pictures::{Kind, from_files, jpeg};
use crate::race::PersonClock;
use crate::store::BackupFile;
use crate::store::sessions::LONGEST_NAME;
use crate::store::times::{BELIEVABLE_MS, NewTime};
use crate::system::Order;
use crate::{App, live, origin, play, practice, puppet, report, screen, web, wifi};

type Ours = Shared<Arc<App>>;

const LARGEST_BODY: usize = 1024 * 1024;
/// With as many solves of one's own as there can be.
const LARGEST_BACKUP: usize = 8 * LARGEST_BODY;

pub fn router(app: Arc<App>) -> Router {
    let mut api = Router::new()
        .route("/state", get(state))
        .route("/ws", get(live::events))
        .route("/actions", post(act))
        .route("/actions/preview", post(preview))
        .route("/stop", post(stop))
        .route("/read", post(read))
        .route("/reading/stickers", put(correct))
        .route("/patterns", get(patterns))
        .merge(practice::routes())
        .route("/cameras/{camera}/stream", get(live::stream))
        .route("/cameras/{camera}/last/{kind}", get(last_picture))
        .route("/lights", post(lights))
        .route("/smart-cubes/{id}/{order}", post(smart_cube))
        .route("/settings", get(settings).put(save_settings))
        .route("/settings/schema", get(schema))
        .route("/settings/versions", get(versions))
        .route("/settings/versions/{version}/restore", post(restore_version))
        .route("/calibration", get(calibration))
        .route("/calibration/{step}", get(calibration_step))
        .route("/calibration/{step}/start", post(calibrate))
        .route("/calibration/{step}/input", post(calibration_input))
        .route("/runs", get(runs))
        .route("/runs/statistics", get(statistics))
        .route("/runs/{id}", get(run))
        .route("/runs/{id}/pictures/{name}", get(run_picture))
        .route("/times", get(times).post(type_time))
        .route("/times/practice", get(times_of_case))
        .route("/times/{id}", get(time).delete(delete_time))
        .route("/times/{id}/restore", post(restore_time))
        .route("/times/{id}/watch", post(watch_again))
        .route("/sessions", post(new_session))
        .route("/sessions/{id}", put(rename_session).delete(delete_session))
        .route("/sessions/{id}/restore", post(restore_session))
        .route("/sessions/{id}/choose", post(choose_session))
        .route("/famous/{id}/play", get(play_times).post(play_solve))
        .route("/famous/{id}/beat", post(beat_famous))
        .route("/race", post(race))
        .route("/puppet", post(follow_hand))
        .route("/duel", post(duel).delete(leave_duel))
        .route("/duel/swapped", post(duel_swapped))
        .route("/duel/clock", post(duel_clock))
        .route("/race/beat", post(beat))
        .route("/race/swapped", post(swapped))
        .route("/race/skip", post(skip))
        .route("/race/clock", post(page_clock))
        .route("/famous", get(library).post(add_solve))
        .route("/famous/check", post(check_solve))
        .route("/famous/{id}", get(famous_solve).delete(delete_solve))
        .route("/famous/{id}/restore", post(restore_solve))
        .route("/wifi", get(wifi::show))
        .route("/wifi/join", post(wifi::join))
        .route("/wifi/own", post(wifi::use_own))
        .route("/wifi/forget", post(wifi::forget))
        .route("/system", get(system))
        .route("/system/log", get(log))
        .route("/system/report", get(bug_report))
        .route("/system/backup", get(backup).post(restore).layer(DefaultBodyLimit::max(LARGEST_BACKUP)))
        .route("/system/{order}", post(order));
    if app.panel.is_some() {
        api = api
            .route("/mock", get(mock_state))
            .route("/mock/scenarios", get(mock_scenarios))
            .route("/mock/actions", post(mock_act))
            .route("/mock/famous", post(look_for_solves));
    }
    if app.mock_screen.is_some() {
        api = api.route("/mock/screen", get(screen::socket::connect));
    }
    Router::new()
        .nest("/api", api)
        .fallback(web::page)
        .method_not_allowed_fallback(wrong_method)
        .layer(DefaultBodyLimit::max(LARGEST_BODY))
        .layer(axum::middleware::from_fn(origin::guard))
        .layer(axum::middleware::from_fn_with_state(app.clone(), wifi::lead))
        .with_state(app)
}

async fn wrong_method() -> Refusal {
    problem("method_not_allowed", "That can't be done with this address.", "Reload the page.").into()
}

async fn state(Shared(app): Ours) -> Json<State> {
    Json(app.state_of(app.machine.snapshot()))
}

// Runs.

/// Adds the spot of a typing mistake to the problem.
fn refuse(app: &App, action: &Action, p: Problem) -> Refusal {
    let at = match action {
        Action::SetScramble { text } | Action::Turns { text } if p.code == "bad_notation" => {
            app.machine.mistake(text)
        }
        // The message says which of the two it is in.
        Action::Repeat { scramble, turns, .. } if p.code == "bad_notation" => {
            let mistake = |text: &String| app.machine.mistake(text);
            mistake(scramble).or_else(|| turns.as_ref().and_then(mistake))
        }
        _ => None,
    };
    Refusal::at(p, at)
}

async fn act(Shared(app): Ours, Body(action): Body<Action>) -> Answer<StatusCode> {
    app.machine.act(action.clone()).await.map_err(|p| refuse(&app, &action, p))?;
    Ok(StatusCode::ACCEPTED)
}

async fn preview(Shared(app): Ours, Body(action): Body<Action>) -> Answer<Json<Plan>> {
    app.machine.preview(action.clone()).await.map(Json).map_err(|p| refuse(&app, &action, p))
}

async fn stop(Shared(app): Ours) -> StatusCode {
    app.machine.stop().await;
    StatusCode::NO_CONTENT
}

async fn patterns(Shared(app): Ours) -> Json<Vec<Pattern>> {
    Json(app.machine.patterns())
}

// Cameras.

async fn read(Shared(app): Ours) -> Answer<Json<Reading>> {
    Ok(Json(app.machine.read().await?))
}

async fn correct(Shared(app): Ours, Body(stickers): Body<Vec<StickerCorrection>>) -> Answer<Json<Reading>> {
    Ok(Json(app.machine.correct(stickers).await?))
}

fn picture(bytes: Vec<u8>, keep: &'static str) -> Response {
    ([(header::CONTENT_TYPE, "image/jpeg"), (header::CACHE_CONTROL, keep)], bytes).into_response()
}

async fn last_picture(Shared(app): Ours, At((camera, kind)): At<(CameraId, Kind)>) -> Answer<Response> {
    let nothing =
        || problem("not_found", "The machine hasn't taken any pictures yet.", "Press Read now first.");
    let bytes = blocking(move || match app.machine.frames() {
        Some(frames) => {
            let shots = if camera == CameraId::Top { &frames.top } else { &frames.lower };
            jpeg(shots, kind).ok()
        }
        // Since a restart there were none, but the last run may have left some.
        None => {
            let name = if camera == CameraId::Top { "top" } else { "lower" };
            app.store.last_pictures(name).and_then(|(short, long)| from_files(short, long, kind))
        }
    });
    Ok(picture(bytes.await?.ok_or_else(nothing)?, "no-store"))
}

#[derive(Deserialize)]
struct LightsOn {
    seconds: u32,
}

async fn lights(Shared(app): Ours, Body(on): Body<LightsOn>) -> Answer<StatusCode> {
    // The Pico allows no more than two minutes.
    app.machine.lights(Duration::from_secs(on.seconds.min(120).into())).await?;
    Ok(StatusCode::NO_CONTENT)
}

// Smart cubes.

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum CubeOrder {
    /// Connect to it, now and from now on.
    Take,
    Forget,
    /// It is solved, whatever it believes.
    Solved,
}

async fn smart_cube(Shared(app): Ours, At((id, order)): At<(Address, CubeOrder)>) -> Answer<StatusCode> {
    let done = match order {
        CubeOrder::Take => app.cubes.take(id).await,
        CubeOrder::Forget => app.cubes.forget(id).await,
        CubeOrder::Solved => app.cubes.solved(id, app.machine.now()),
    };
    if done { Ok(StatusCode::NO_CONTENT) } else { Err(Refusal::not_found("smart cube")) }
}

// Settings and calibration.

async fn settings(Shared(app): Ours) -> Json<Settings> {
    Json(app.machine.snapshot().settings)
}

async fn save_settings(Shared(app): Ours, Body(new): Body<Settings>) -> Answer<Json<Settings>> {
    Ok(Json(app.machine.save_settings(new).await?))
}

async fn schema(Shared(app): Ours) -> Json<Vec<SettingDef>> {
    Json(app.machine.schema())
}

async fn versions(Shared(app): Ours) -> Answer<Json<Vec<SettingsVersion>>> {
    Ok(Json(blocking(move || app.store.settings_versions()).await??))
}

async fn restore_version(Shared(app): Ours, At(version): At<i64>) -> Answer<Json<Settings>> {
    Ok(Json(app.machine.restore_settings(version).await?))
}

async fn calibration(Shared(app): Ours) -> Json<Calibration> {
    Json(app.machine.snapshot().calibration)
}

async fn calibration_step(
    Shared(app): Ours,
    At(step): At<CalibrationStep>,
) -> Answer<Json<CalibrationStatus>> {
    let steps = app.machine.snapshot().calibration.steps;
    steps.into_iter().find(|s| s.step == step).map(Json).ok_or_else(|| Refusal::not_found("step"))
}

async fn calibrate(Shared(app): Ours, At(step): At<CalibrationStep>) -> Answer<StatusCode> {
    app.machine.calibrate(step).await?;
    Ok(StatusCode::ACCEPTED)
}

async fn calibration_input(
    Shared(app): Ours,
    At(step): At<CalibrationStep>,
    Body(input): Body<CalibrationInput>,
) -> Answer<StatusCode> {
    app.machine.calibration_input(step, input).await?;
    Ok(StatusCode::ACCEPTED)
}

// History.

#[derive(Deserialize)]
struct Which {
    before: Option<i64>,
    outcome: Option<Outcome>,
    limit: Option<u32>,
}

async fn runs(Shared(app): Ours, Asked(which): Asked<Which>) -> Answer<Json<RunPage>> {
    let limit = which.limit.unwrap_or(50).clamp(1, 500);
    Ok(Json(blocking(move || app.store.runs(which.before, which.outcome, limit)).await??))
}

async fn statistics(Shared(app): Ours) -> Answer<Json<Statistics>> {
    Ok(Json(blocking(move || app.store.statistics()).await??))
}

async fn run(Shared(app): Ours, At(id): At<i64>) -> Answer<Json<RunDetail>> {
    blocking(move || app.store.run(id)).await??.map(Json).ok_or_else(|| Refusal::not_found("run"))
}

async fn run_picture(Shared(app): Ours, At((id, name)): At<(i64, String)>) -> Answer<Response> {
    let bytes = blocking(move || app.store.picture(id, &name)).await?;
    let gone = || {
        problem("not_found", "This picture has been deleted.", "On the Tune page you can keep more of them.")
    };
    Ok(picture(bytes.ok_or_else(gone)?, "private, max-age=86400"))
}

// Times of solves by hand.

const MOST_TIMES: u32 = 100_000;

#[derive(Deserialize)]
struct Newest {
    limit: Option<u32>,
}

async fn times(Shared(app): Ours, Asked(newest): Asked<Newest>) -> Answer<Json<TimesOverview>> {
    let limit = newest.limit.unwrap_or(50).min(MOST_TIMES);
    Ok(Json(blocking(move || app.store.times(limit)).await??))
}

#[derive(Deserialize)]
struct NewestOfCase {
    case: String,
    limit: Option<u32>,
}

async fn times_of_case(
    Shared(app): Ours,
    Asked(newest): Asked<NewestOfCase>,
) -> Answer<Json<Vec<TimeSummary>>> {
    let limit = newest.limit.unwrap_or(50).min(MOST_TIMES);
    Ok(Json(blocking(move || app.store.times_of_case(&newest.case, limit)).await??))
}

#[derive(Deserialize)]
struct TypedTime {
    ms: u32,
    scramble: Option<String>,
}

const LONGEST_SCRAMBLE: usize = 500;

/// Keeps a time that somebody has typed in.
async fn type_time(Shared(app): Ours, Body(typed): Body<TypedTime>) -> Answer<Json<Time>> {
    if !(1..=3_600_000).contains(&typed.ms) {
        return Err(problem("bad_request", "That time can't be right.", "Use one of up to an hour.").into());
    }
    let words = typed.scramble.iter().flat_map(|s| s.split_whitespace()).collect::<Vec<_>>();
    let scramble = Some(words.join(" ")).filter(|s| !s.is_empty());
    if let Some(text) = &scramble {
        if text.chars().count() > LONGEST_SCRAMBLE {
            let fix = format!("Use at most {LONGEST_SCRAMBLE} letters.");
            return Err(problem("too_long", "That scramble is too long.", fix).into());
        }
        if let Some(at) = app.machine.mistake(text) {
            let wrong =
                problem("bad_notation", "That scramble can't be read.", "Correct it, or leave it out.");
            return Err(Refusal::at(wrong, Some(at)));
        }
    }
    let new = NewTime { scramble, ..NewTime::new(TimeSource::Typed, app.machine.now(), typed.ms) };
    Ok(Json(blocking(move || app.store.add_time(&new)).await??))
}

async fn time(Shared(app): Ours, At(id): At<i64>) -> Answer<Json<Time>> {
    blocking(move || app.store.time(id)).await??.map(Json).ok_or_else(|| Refusal::not_found("time"))
}

/// The answer to a change of the thing with some number, which may not exist.
fn changed(what: &str, there: bool) -> Answer<StatusCode> {
    if there { Ok(StatusCode::NO_CONTENT) } else { Err(Refusal::not_found(what)) }
}

async fn delete_time(Shared(app): Ours, At(id): At<i64>) -> Answer<StatusCode> {
    changed("time", blocking(move || app.store.keep_time(id, false)).await??)
}

async fn restore_time(Shared(app): Ours, At(id): At<i64>) -> Answer<StatusCode> {
    changed("time", blocking(move || app.store.keep_time(id, true)).await??)
}

/// Answers with the number of the new session, which is chosen now.
async fn new_session(Shared(app): Ours) -> Answer<Json<i64>> {
    let now = app.machine.now();
    Ok(Json(blocking(move || app.store.new_session(now)).await??))
}

async fn choose_session(Shared(app): Ours, At(id): At<i64>) -> Answer<StatusCode> {
    changed("session", blocking(move || app.store.choose_session(id)).await??)
}

async fn delete_session(Shared(app): Ours, At(id): At<i64>) -> Answer<StatusCode> {
    let now = app.machine.now();
    changed("session", blocking(move || app.store.delete_session(id, now)).await??)
}

async fn restore_session(Shared(app): Ours, At(id): At<i64>) -> Answer<StatusCode> {
    changed("session", blocking(move || app.store.restore_session(id)).await??)
}

#[derive(Deserialize)]
struct NewName {
    name: String,
}

async fn rename_session(Shared(app): Ours, At(id): At<i64>, Body(new): Body<NewName>) -> Answer<StatusCode> {
    let name = new.name.trim().to_string();
    if !(1..=LONGEST_NAME).contains(&name.chars().count()) {
        let fix = format!("Use 1 to {LONGEST_NAME} letters.");
        return Err(problem("bad_request", "A session can't have that name.", fix).into());
    }
    changed("session", blocking(move || app.store.rename_session(id, &name)).await??)
}

// Races.

/// The machine repeats a solve that was done with a smart cube.
async fn watch_again(Shared(app): Ours, At(id): At<i64>, Body(watch): Body<Watch>) -> Answer<StatusCode> {
    let store = app.store.clone();
    let time = blocking(move || store.time(id)).await??;
    let time = time.ok_or_else(|| Refusal::not_found("time"))?;
    app.machine.act(play::again(&time, watch.pace)?).await?;
    Ok(StatusCode::ACCEPTED)
}

/// Begins a round.
async fn duel(Shared(app): Ours, Body(start): Body<DuelStart>) -> Answer<StatusCode> {
    app.duels.begin(start).await?;
    Ok(StatusCode::ACCEPTED)
}

async fn duel_swapped(Shared(app): Ours) -> Answer<StatusCode> {
    app.duels.swapped().await?;
    Ok(StatusCode::ACCEPTED)
}

async fn leave_duel(Shared(app): Ours) -> StatusCode {
    app.duels.leave();
    StatusCode::NO_CONTENT
}

/// A clock that the web page runs for one of the two.
async fn duel_clock(Shared(app): Ours, Body(clock): Body<DuelClock>) -> Answer<StatusCode> {
    let id = ClockId::Page(clock.side.into());
    let now = if clock.running { PersonClock::Started { ago: Duration::ZERO } } else { PersonClock::Stopped };
    app.duels.clock(id, now);
    // Less than a second was a slip of the finger.
    if let Some(ms) = clock.ms.filter(|ms| !clock.running && BELIEVABLE_MS.contains(ms)) {
        let new = NewTime { clock: Some(id), ..NewTime::new(TimeSource::Page, app.machine.now(), ms) };
        blocking(move || app.store.add_time(&new)).await??;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// The machine does what somebody's smart cube does.
async fn follow_hand(Shared(app): Ours) -> Answer<StatusCode> {
    puppet::start(&app.machine, &app.cubes).await?;
    Ok(StatusCode::ACCEPTED)
}

async fn race(Shared(app): Ours, Body(start): Body<RaceStart>) -> Answer<StatusCode> {
    app.races.race(start).await?;
    Ok(StatusCode::ACCEPTED)
}

/// Gives somebody the scramble of a solve that they want to beat.
async fn beat(Shared(app): Ours, Body(start): Body<BeatStart>) -> Answer<StatusCode> {
    let at = app.machine.mistake(&start.scramble);
    app.races.beat(start).await.map_err(|p| Refusal::at(p, at))?;
    Ok(StatusCode::ACCEPTED)
}

async fn swapped(Shared(app): Ours) -> Answer<StatusCode> {
    app.races.swapped().await?;
    Ok(StatusCode::ACCEPTED)
}

async fn skip(Shared(app): Ours) -> Answer<StatusCode> {
    app.races.skip().await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The clock on the web page, which the page itself runs.
async fn page_clock(Shared(app): Ours, Body(clock): Body<PageClock>) -> Answer<StatusCode> {
    let now = if clock.running { PersonClock::Started { ago: Duration::ZERO } } else { PersonClock::Stopped };
    app.races.clock(TimeSource::Page, now);
    // Less than a second was a slip of the finger.
    if let Some(ms) = clock.ms.filter(|ms| !clock.running && (1000..=3_600_000).contains(ms)) {
        let new = NewTime::new(TimeSource::Page, app.machine.now(), ms);
        blocking(move || app.store.add_time(&new)).await??;
    }
    Ok(StatusCode::NO_CONTENT)
}

// The library of famous solves.

async fn library(Shared(app): Ours) -> Answer<Json<Library>> {
    Ok(Json(blocking(move || app.famous.library()).await??))
}

async fn famous_solve(Shared(app): Ours, At(id): At<String>) -> Answer<Json<FamousSolve>> {
    blocking(move || app.famous.one(&id)).await??.map(Json).ok_or_else(|| Refusal::not_found("solve"))
}

/// How long it would take to show this solve. It depends on the tips and the speed.
async fn play_times(Shared(app): Ours, At(id): At<String>) -> Answer<Json<PlayTimes>> {
    let solve = solve_of(&app, id).await?;
    Ok(Json(play::times(&app.machine, &solve).await?))
}

async fn solve_of(app: &Arc<App>, id: String) -> Answer<FamousSolve> {
    let app = app.clone();
    blocking(move || app.famous.one(&id)).await??.ok_or_else(|| Refusal::not_found("solve"))
}

async fn play_solve(Shared(app): Ours, At(id): At<String>, Body(asked): Body<Play>) -> Answer<StatusCode> {
    let action = play::action(&solve_of(&app, id).await?, asked.how)?;
    app.machine.act(action).await?;
    Ok(StatusCode::ACCEPTED)
}

async fn beat_famous(Shared(app): Ours, At(id): At<String>) -> Answer<StatusCode> {
    app.races.beat(play::to_beat(&solve_of(&app, id).await?)?).await?;
    Ok(StatusCode::ACCEPTED)
}

async fn check_solve(Body(typed): Body<Typed>) -> Json<SolveCheck> {
    Json(typed.check())
}

/// Answers with the id of the new one.
async fn add_solve(Shared(app): Ours, Body(typed): Body<Typed>) -> Answer<Json<String>> {
    Ok(Json(blocking(move || app.famous.add(typed)).await???))
}

async fn delete_solve(Shared(app): Ours, At(id): At<String>) -> Answer<StatusCode> {
    changed("solve of your own", blocking(move || app.famous.keep(&id, false)).await??)
}

async fn restore_solve(Shared(app): Ours, At(id): At<String>) -> Answer<StatusCode> {
    changed("solve of your own", blocking(move || app.famous.keep(&id, true)).await??)
}

// System.

fn info(app: &App) -> SystemInfo {
    let health = app.machine.health();
    SystemInfo {
        version: app.mode.version.clone(),
        firmware: health.firmware,
        firmware_matches: health.firmware_matches,
        uptime_s: app.vitals.uptime_s(),
        temperature_c: app.vitals.temperature_c(),
        power_warning: app.vitals.power_warning(),
        power_safe: app.storage.power_safe,
        free_bytes: app.vitals.free_bytes(&app.data),
        link_errors: health.link_errors,
        camera_restarts: health.camera_restarts,
        screen: app.screen.borrow().clone(),
        receivers: app.receivers.describe(),
    }
}

async fn system(Shared(app): Ours) -> Answer<Json<SystemInfo>> {
    Ok(Json(blocking(move || info(&app)).await?))
}

async fn log(Shared(app): Ours) -> Json<Vec<LogLine>> {
    Json(app.logs.recent())
}

fn download(name: &str, kind: &'static str, bytes: Vec<u8>) -> Response {
    let headers = [
        (header::CONTENT_TYPE, kind.to_string()),
        (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{name}\"")),
        (header::CACHE_CONTROL, "no-store".into()),
    ];
    (headers, bytes).into_response()
}

fn failed(e: impl std::fmt::Display) -> Refusal {
    tracing::error!("answering the page failed: {e}");
    internal().into()
}

async fn bug_report(Shared(app): Ours) -> Answer<Response> {
    let backup = serde_json::to_string_pretty(&app.machine.backup().await?).map_err(failed)?;
    let bytes = blocking(move || {
        let system = serde_json::to_string_pretty(&info(&app))?;
        report::write(&app, &[("system.json", system), ("backup.json", backup)])
    });
    Ok(download("sirtwist-report.zip", "application/zip", bytes.await?.map_err(failed)?))
}

async fn backup(Shared(app): Ours) -> Answer<Response> {
    let (machine, backup) = (app.store.mode().into(), app.machine.backup().await?);
    let own_solves = blocking(move || app.famous.own()).await??;
    let file = BackupFile { machine, backup, own_solves };
    let bytes = serde_json::to_vec_pretty(&file).map_err(failed)?;
    Ok(download("sirtwist-backup.json", "application/json", bytes))
}

async fn restore(Shared(app): Ours, Body(file): Body<serde_json::Value>) -> Answer<Json<Settings>> {
    let file: BackupFile = serde_json::from_value(file).map_err(|e| {
        tracing::warn!("a backup couldn't be read: {e}");
        problem(
            "bad_request",
            "That file isn't a backup of this machine.",
            "Choose a file named sirtwist-backup.json.",
        )
    })?;
    if file.machine != app.store.mode() {
        let message = format!("That backup is from a machine with {}.", file.machine);
        return Err(problem("wrong_backup", message, "Choose a backup of this machine.").into());
    }
    let settings = app.machine.restore(file.backup).await?;
    blocking(move || app.famous.restore(file.own_solves)).await??;
    Ok(Json(settings))
}

async fn order(Shared(app): Ours, At(order): At<Order>) -> Answer<StatusCode> {
    let now = app.machine.snapshot();
    if now.run.is_some() || now.calibration.active.is_some() {
        return Err(busy().into());
    }
    tracing::warn!("{order:?} was asked for from the web page");
    app.machine.flush().await;
    blocking(move || app.control.order(order)).await??;
    Ok(StatusCode::ACCEPTED)
}

// The mock machine.

fn panel(app: &App) -> Answer<&Arc<dyn crate::Panel>> {
    app.panel.as_ref().ok_or_else(|| Refusal::not_found("address"))
}

async fn mock_state(Shared(app): Ours) -> Answer<Json<MockState>> {
    Ok(Json(panel(&app)?.state().borrow().clone()))
}

async fn mock_scenarios(Shared(app): Ours) -> Answer<Json<Vec<MockScenario>>> {
    Ok(Json(panel(&app)?.scenarios()))
}

/// Something new has come.
async fn look_for_solves(Shared(app): Ours) -> Answer<StatusCode> {
    app.famous.look_for_news().await.map_err(failed)?;
    Ok(StatusCode::NO_CONTENT)
}

async fn mock_act(Shared(app): Ours, Body(action): Body<MockAction>) -> Answer<StatusCode> {
    panel(&app)?.act(action).await?;
    Ok(StatusCode::NO_CONTENT)
}
