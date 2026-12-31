//! The card's memory asked of Windows as the least the game needs (`LARP_CARD_RESERVE`).
//!
//! When the programs on a PC want more of the card's memory than there is, Windows moves
//! some of it to the PC's memory. `IDXGIAdapter3::SetVideoMemoryReservation` is a hint for
//! whose memory to leave in place; it raises no budget. What is asked is what Windows
//! offers, once, right before the swap chain is made. By itself only on cards of 3 GB up
//! to under 10 GiB; no gain has been measured with this build.
//!
//! After Suspect's `cardmem/reserve.rs` and larp-more-better pull request 740
//! (GPL-3.0-or-later).

const LEAST_CARD: u64 = 3 << 30;
const CARDS_UNDER: u64 = 10 << 30;

/// What `LARP_CARD_RESERVE` asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ask {
    /// Unset: all that is offered, on small cards only.
    Auto,
    Off,
    /// All that is offered, on any card.
    On,
    /// This many bytes at most, on any card.
    Bytes(u64),
}

pub(crate) fn parse(value: Option<&str>) -> Ask {
    let word = value.unwrap_or_default().trim().to_ascii_lowercase();
    match word.as_str() {
        "" => Ask::Auto,
        "0" | "off" | "false" | "no" => Ask::Off,
        "1" | "on" | "true" | "yes" => Ask::On,
        _ => match word.parse::<u64>().ok().and_then(|mb| mb.checked_mul(1 << 20)) {
            Some(bytes) => Ask::Bytes(bytes),
            None => {
                tracing::warn!(value = %word, "card memory: LARP_CARD_RESERVE is neither on, off nor whole MB; left at its default");
                Ask::Auto
            }
        },
    }
}

/// The bytes to reserve on a card of `dedicated` bytes where Windows offers `offered`.
/// `limit` is the launch's own lower budget (0: none), which this never passes.
pub(crate) fn amount(ask: Ask, dedicated: u64, offered: u64, limit: u64) -> u64 {
    let wanted = match ask {
        Ask::Off => 0,
        Ask::Auto if !(LEAST_CARD..CARDS_UNDER).contains(&dedicated) => 0,
        Ask::Auto | Ask::On => offered,
        Ask::Bytes(bytes) => bytes.min(offered),
    };
    if limit == 0 { wanted } else { wanted.min(limit) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1 << 20;

    #[test]
    fn only_small_cards_ask_by_themselves() {
        // As cards sold with 4, 6 and 8 GB report themselves.
        for card in [3935, 5996, 7957, 8176] {
            assert_eq!(amount(Ask::Auto, card * MB, 3000 * MB, 0), 3000 * MB, "{card}");
        }
        for card in [0, 2048, 10240, 12282, 16304] {
            assert_eq!(amount(Ask::Auto, card * MB, 3000 * MB, 0), 0, "{card}");
        }
    }

    #[test]
    fn never_more_than_offered_or_than_the_launch_allows() {
        assert_eq!(amount(Ask::On, 16304 * MB, 7000 * MB, 0), 7000 * MB);
        assert_eq!(amount(Ask::Bytes(9000 * MB), 7957 * MB, 3700 * MB, 0), 3700 * MB);
        assert_eq!(amount(Ask::Auto, 7957 * MB, 3700 * MB, 2048 * MB), 2048 * MB);
        assert_eq!(amount(Ask::Off, 7957 * MB, 3700 * MB, 0), 0);
    }

    #[test]
    fn the_switch_takes_words_and_megabytes() {
        for (value, ask) in [
            (None, Ask::Auto), (Some(" "), Ask::Auto), (Some("OFF"), Ask::Off), (Some("0"), Ask::Off),
            (Some("1"), Ask::On), (Some("yes"), Ask::On), (Some("2048"), Ask::Bytes(2048 * MB)), (Some("half"), Ask::Auto),
        ] {
            assert_eq!(parse(value), ask, "{value:?}");
        }
    }
}
