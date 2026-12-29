//! What listens for real speed mats and smart cubes. A mock machine has its own besides.

use std::path::PathBuf;
use std::sync::Arc;

use twist_api::Receiver;
use twist_machine::hardware::MatPort;
use twist_smartcube::radio::{Both, Radio, Watched};

use crate::cubes::NoRadio;
use crate::mats::serial::SerialMat;

/// A choice in `/etc/sirtwist.conf`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Use {
    /// On in the machine, and off on anybody's own computer.
    #[default]
    Auto,
    On,
    Off,
}

impl Use {
    pub fn parse(text: &str) -> Result<Self, String> {
        match text.trim().to_lowercase().as_str() {
            "" | "auto" => Ok(Use::Auto),
            // The file says "real" and "mock" about everything else.
            "on" | "real" => Ok(Use::On),
            "off" | "mock" => Ok(Use::Off),
            _ => Err("use auto, on or off".into()),
        }
    }

    pub fn is_on(self, in_machine: bool) -> bool {
        self == Use::On || (self == Use::Auto && in_machine)
    }
}

/// Each may be missing. Then it's looked for again and again, and nothing else notices.
#[derive(Default)]
pub struct Receivers {
    ports: Vec<Arc<SerialMat>>,
    radio: Option<Arc<Watched>>,
}

impl Receivers {
    pub fn new(ports: Vec<PathBuf>, radio: Option<Arc<dyn Radio>>) -> Self {
        let ports = ports.into_iter().map(|port| Arc::new(SerialMat::new(port))).collect();
        Receivers { ports, radio: radio.map(|r| Arc::new(Watched::new(r))) }
    }

    /// All jacks, the real ones first.
    pub fn jacks(&self, mock: Option<Arc<dyn MatPort>>) -> Vec<Arc<dyn MatPort>> {
        self.ports.iter().map(|port| port.clone() as Arc<dyn MatPort>).chain(mock).collect()
    }

    pub fn radio(&self, mock: Option<Arc<dyn Radio>>) -> Arc<dyn Radio> {
        match (self.radio.clone(), mock) {
            (Some(real), Some(mock)) => Arc::new(Both::new(real, mock)),
            (Some(real), None) => real,
            (None, Some(mock)) => mock,
            (None, None) => Arc::new(NoRadio),
        }
    }

    pub fn describe(&self) -> Vec<Receiver> {
        let port = |(jack, port): (u32, &Arc<SerialMat>)| Receiver {
            name: format!("Mat {jack}"),
            trouble: port.trouble(),
        };
        let radio = self.radio.iter().map(|radio| Receiver {
            name: "Bluetooth".into(),
            trouble: radio.trouble().map(|e| e.to_string()),
        });
        (1..).zip(&self.ports).map(port).chain(radio).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_computer_uses_its_own_receivers_only_when_asked() {
        for (text, in_machine, elsewhere) in
            [("auto", true, false), ("", true, false), ("on", true, true), ("Off", false, false)]
        {
            let choice = Use::parse(text).unwrap();
            assert_eq!((choice.is_on(true), choice.is_on(false)), (in_machine, elsewhere), "{text}");
        }
        assert!(Use::parse("maybe").is_err());
    }
}
