//! The Wi-Fi in words.
use twist_screen::{Net, Wifi};

use crate::look::Look;
use crate::words::{copy, join};

pub(crate) fn look(wifi: &Wifi, look: &mut Look) {
    look.has_wifi = true;
    look.own_net_open = wifi.own_open && wifi.own.is_some();
    look.can_open_own_net = !wifi.own_chosen && !matches!(wifi.now, Net::Missing | Net::Joining);
    look.is_reachable = !wifi.ip.is_empty();
    copy(&mut look.wifi_failed, &wifi.failed);
    if let Some(own) = &wifi.own {
        copy(&mut look.own_net, &own.name);
        copy(&mut look.own_password, &own.password);
        copy(&mut look.own_code, &own.code);
    }
    let title = &mut look.wifi_title;
    match wifi.now {
        _ if look.own_net_open => copy(title, "Its own Wi-Fi is open"),
        Net::Missing => copy(title, "The Wi-Fi doesn't answer"),
        Net::Alone | Net::Own => copy(title, "Not in any Wi-Fi yet"),
        Net::Joining => join(title, &["Getting into ", &wifi.name]),
        Net::Joined => copy(title, &wifi.name),
    }
    let text = &mut look.wifi_text;
    match wifi.now {
        _ if look.own_net_open => {
            copy(text, "Scan this with your phone. Its page for the Wi-Fi opens by itself.")
        }
        Net::Missing => copy(text, "Everything else works without it. A network cable does as well."),
        Net::Alone | Net::Own => {
            copy(text, "It looks for one that it knows, and opens its own if there is none.")
        }
        Net::Joining => copy(text, "That takes half a minute at most."),
        Net::Joined if wifi.ip.is_empty() => copy(text, "Choose another one on the web page, under System."),
        Net::Joined => {
            join(
                text,
                &["Its address there is ", &wifi.ip, ". Choose another Wi-Fi on the web page, under System."],
            );
        }
    }
}
