// VODKA Continued, 2026-12-29. Apply Normal's loopback rules (ce75e9b6) to title and movie imports.
use std::ffi::{CStr, c_void};
use std::ptr::null;
use std::sync::LazyLock;

use larp_pe::ImportSymbol;
use windows_sys::Win32::Foundation::{ERROR_PROC_NOT_FOUND, HMODULE, SetLastError};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleA;

use super::imports::Ours;
use super::program::of_windows;

#[path = "../../../../../crates/larp-hle/src/modules/net/loopback.rs"]
mod loopback;

const SOCKETS: &str = "WS2_32.dll";
const REQUESTS: &str = "WINHTTP.dll";

fn function(dll: &str, name: &str) -> Option<usize> {
    of_windows(dll, &ImportSymbol::Name { hint: 0, name: name.to_owned() })
}

// Only the original title slots are mandatory. A second slot or a named
// lookup must reach the same function, including the Winsock 1.1 aliases.
const NUMBERS: &[(&str, &str)] = &[
    ("#1", "accept"), ("#2", "bind"), ("#3", "closesocket"), ("#4", "connect"),
    ("#6", "getsockname"), ("#7", "getsockopt"), ("#9", "htons"), ("#10", "ioctlsocket"),
    ("#11", "inet_addr"), ("#13", "listen"), ("#16", "recv"), ("#17", "recvfrom"),
    ("#18", "select"), ("#19", "send"), ("#20", "sendto"), ("#21", "setsockopt"),
    ("#22", "shutdown"), ("#23", "socket"), ("#52", "gethostbyname"), ("#57", "gethostname"),
    ("#111", "WSAGetLastError"), ("#115", "WSAStartup"), ("#151", "__WSAFDIsSet"),
];
const OPTIONAL_NUMBERS: &[(&str, &str)] = &[
    ("#5", "getpeername"), ("#8", "htonl"), ("#12", "inet_ntoa"), ("#14", "ntohl"),
    ("#15", "ntohs"), ("#112", "WSASetLastError"), ("#116", "WSACleanup"),
];
const HTTP: &[&str] = &[
    "WinHttpAddRequestHeaders", "WinHttpCloseHandle", "WinHttpConnect", "WinHttpCrackUrl",
    "WinHttpOpen", "WinHttpOpenRequest", "WinHttpQueryDataAvailable", "WinHttpQueryHeaders",
    "WinHttpReadData", "WinHttpReceiveResponse", "WinHttpSendRequest", "WinHttpSetOption",
    "WinHttpSetStatusCallback", "WinHttpSetTimeouts", "WinHttpWriteData",
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Api {
    Sockets,
    Requests,
}

impl Api {
    pub(super) fn library(name: &str) -> Option<Self> {
        let name = name.rsplit(['/', '\\']).next()?;
        if name.eq_ignore_ascii_case(SOCKETS) || name.eq_ignore_ascii_case("ws2_32") {
            Some(Self::Sockets)
        } else if name.eq_ignore_ascii_case(REQUESTS) || name.eq_ignore_ascii_case("winhttp") {
            Some(Self::Requests)
        } else {
            None
        }
    }

    pub(super) fn lookup(self, name: &str) -> Option<usize> {
        if (self == Self::Requests) != name.starts_with("WinHttp") {
            return None;
        }
        let name = NUMBERS.iter().chain(OPTIONAL_NUMBERS).find_map(|&(n, text)| (name == n).then_some(text)).unwrap_or(name);
        if let Some((_, address)) = loopback::exports().into_iter().find(|&(symbol, _)| symbol == name) {
            return Some(address);
        }
        // Calls with no new destination. Only these go straight to Windows.
        static LOCAL: LazyLock<Vec<Ours>> = LazyLock::new(|| {
            let sockets = NUMBERS.iter().chain(OPTIONAL_NUMBERS).map(|&(_, name)| name)
                .chain(["getaddrinfo", "freeaddrinfo", "FreeAddrInfoW", "FreeAddrInfoExW", "FreeAddrInfoEx",
                    "WSAGetOverlappedResult", "WSASocketW", "WSASocketA",
                    "WSARecv", "WSARecvFrom", "WSASend", "WSAPoll", "WSACreateEvent", "WSACloseEvent",
                    "WSAEventSelect", "WSAEnumNetworkEvents", "WSAWaitForMultipleEvents",
                    "inet_pton", "inet_ntop"])
                .map(|name| (SOCKETS, name));
            let requests = HTTP.iter().copied().chain(["WinHttpQueryOption", "WinHttpSetCredentials",
                "WinHttpQueryAuthSchemes", "WinHttpWebSocketCompleteUpgrade", "WinHttpWebSocketSend",
                "WinHttpWebSocketReceive", "WinHttpWebSocketShutdown", "WinHttpWebSocketClose",
                "WinHttpWebSocketQueryCloseStatus"]).map(|name| (REQUESTS, name));
            sockets.chain(requests)
                .filter(|(_, name)| !loopback::exports().iter().any(|(symbol, _)| name == symbol))
                .filter_map(|(dll, name)| Some((dll, name, function(dll, name)?)))
                .collect()
        });
        LOCAL.iter().find_map(|&(_, symbol, address)| (name == symbol).then_some(address))
    }
}

pub(super) fn imports() -> Vec<Ours> {
    let sockets = NUMBERS.iter().map(|&(ordinal, _)| ordinal).chain(["getaddrinfo", "freeaddrinfo"])
        .map(|name| (SOCKETS, name, Api::Sockets.lookup(name).unwrap_or(no_socket as *const () as usize)));
    let requests = HTTP.iter().map(|&name| (REQUESTS, name, Api::Requests.lookup(name).unwrap_or(no_request as *const () as usize)));
    sockets.chain(requests).collect()
}

extern "system" fn no_socket() -> isize {
    // SAFETY: only this thread's last error.
    unsafe { SetLastError(ERROR_PROC_NOT_FOUND) };
    -1
}

extern "system" fn no_request() -> usize {
    // SAFETY: only this thread's last error.
    unsafe { SetLastError(ERROR_PROC_NOT_FOUND) };
    0
}

// An unknown function of these two DLLs must not fall through to an
// unchecked host lookup. Other modules retain their own exports.
pub(super) fn procedure(module: HMODULE, name: *const u8) -> Option<*const c_void> {
    if module.is_null() {
        return None;
    }
    let api = [(Api::Sockets, c"ws2_32.dll"), (Api::Requests, c"winhttp.dll")]
        .into_iter().find_map(|(api, dll)| {
            // SAFETY: static NUL-terminated DLL names. No module is loaded here.
            (unsafe { GetModuleHandleA(dll.as_ptr().cast()) } == module).then_some(api)
        })?;
    let address = if (name as usize) < 0x1_0000 {
        api.lookup(&format!("#{}", name as usize))
    } else {
        // SAFETY: GetProcAddress takes either an ordinal or a NUL-terminated symbol.
        unsafe { CStr::from_ptr(name.cast()) }.to_str().ok().and_then(|name| api.lookup(name))
    };
    Some(address.map_or_else(|| {
        // SAFETY: only this thread's last error.
        unsafe { SetLastError(ERROR_PROC_NOT_FOUND) };
        null()
    }, |at| at as *const c_void))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_guarded_names_and_numbers_resolve_only_in_their_own_library() {
        for (name, address) in loopback::exports() {
            let (dll, other) = if name.starts_with("WinHttp") {
                (Api::Requests, Api::Sockets)
            } else {
                (Api::Sockets, Api::Requests)
            };
            assert_eq!(dll.lookup(name), Some(address), "{name}");
            assert_eq!(other.lookup(name), None, "{name}");
        }
        assert_eq!(Api::Sockets.lookup("#52"), Api::Sockets.lookup("gethostbyname"));
        assert_eq!(Api::Sockets.lookup("#102"), Api::Sockets.lookup("WSAAsyncGetHostByAddr"));
        assert!(Api::library("notws2_32.dll").is_none());
        assert!(Api::library(r"sub\WS2_32").is_some());
    }

    #[test]
    fn indirect_socket_and_request_calls_obey_the_same_policy() {
        let required = imports();
        assert_eq!(required.len(), 40);
        for (dll, api, name, ordinal) in [
            (c"ws2_32.dll", Api::Sockets, c"connect", 4),
            (c"ws2_32.dll", Api::Sockets, c"sendto", 20),
            (c"winhttp.dll", Api::Requests, c"WinHttpSendRequest", 0),
        ] {
            // SAFETY: system libraries already resolved above. Only compare addresses.
            let module = unsafe { GetModuleHandleA(dll.as_ptr().cast()) };
            assert!(!module.is_null());
            let expected = api.lookup(name.to_str().unwrap()).unwrap() as *const c_void;
            assert_eq!(procedure(module, name.as_ptr().cast()), Some(expected));
            if ordinal != 0 {
                assert_eq!(procedure(module, std::ptr::without_provenance(ordinal)), Some(expected));
            }
            assert_eq!(procedure(module, c"NotAnExport".as_ptr().cast()), Some(null()));
        }
    }
}
