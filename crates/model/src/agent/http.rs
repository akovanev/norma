//! Just enough HTTP to ask a server on this machine: one request a
//! connection, no TLS, and an answer read a line at a time as it comes.

use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpStream, ToSocketAddrs},
    time::Duration,
};

/// How long a server is given to take the connection.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
/// The longest line of headers that is read.
const LONGEST_HEADER: u64 = 16 * 1024;

/// An answer whose head has been read, and whose body is still to come.
pub(crate) struct Response {
    pub status: u16,
    body: BufReader<Body>,
}

/// The body of an answer, however its length is told.
enum Body {
    /// In chunks, each after a line that says how long it is.
    Chunked {
        from: BufReader<TcpStream>,
        /// What is left of the chunk being read.
        left: u64,
        /// The chunk of no length, which ends the body, has come.
        done: bool,
        /// A chunk has been read, so a line break comes before the next.
        started: bool,
    },
    /// Of a length told in the head.
    Sized(io::Take<BufReader<TcpStream>>),
    /// To the end of the connection.
    ToEnd(BufReader<TcpStream>),
}

impl Read for Body {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        match self {
            Body::Sized(from) => from.read(buffer),
            Body::ToEnd(from) => from.read(buffer),
            Body::Chunked {
                from,
                left,
                done,
                started,
            } => {
                if *done || buffer.is_empty() {
                    return Ok(0);
                }
                if *left == 0 {
                    let mut line = String::new();
                    if *started {
                        // The line break that ends the chunk before.
                        from.by_ref().take(LONGEST_HEADER).read_line(&mut line)?;
                        line.clear();
                    }
                    if from.by_ref().take(LONGEST_HEADER).read_line(&mut line)? == 0 {
                        return Err(io::ErrorKind::UnexpectedEof.into());
                    }
                    // "1a;name=value": only the length matters.
                    let length = line.trim().split(';').next().unwrap_or("").trim();
                    *left = u64::from_str_radix(length, 16)
                        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "not a chunk"))?;
                    *started = true;
                    if *left == 0 {
                        *done = true;
                        return Ok(0);
                    }
                }
                let most = buffer
                    .len()
                    .min(usize::try_from(*left).unwrap_or(usize::MAX));
                let read = from.read(&mut buffer[..most])?;
                if read == 0 {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
                *left -= read as u64;
                Ok(read)
            }
        }
    }
}

impl Response {
    /// Reads the next line of the body into `line`, without its break.
    /// Says whether there was one.
    pub(crate) fn read_line(&mut self, line: &mut String) -> io::Result<bool> {
        line.clear();
        if self.body.read_line(line)? == 0 {
            return Ok(false);
        }
        while line.ends_with(['\n', '\r']) {
            line.pop();
        }
        Ok(true)
    }

    /// The rest of the body.
    pub(crate) fn text(mut self) -> io::Result<String> {
        let mut text = String::new();
        self.body.read_to_string(&mut text)?;
        Ok(text)
    }
}

/// Where a server is, from how it is told: `host`, `host:port`,
/// `http://host:port/`; the usual `port` without one, and this machine
/// for a server that listens to every address.
pub(crate) fn address(told: &str, port: u16) -> String {
    let told = told.trim();
    let told = told.strip_prefix("http://").unwrap_or(told);
    let told = told.split('/').next().unwrap_or("");
    let (host, port) = match told.rsplit_once(':') {
        Some((host, told_port)) if !host.contains(':') || host.ends_with(']') => {
            (host, told_port.parse().unwrap_or(port))
        }
        _ => (told, port),
    };
    let host = match host {
        "" | "0.0.0.0" => "127.0.0.1",
        host => host,
    };
    format!("{host}:{port}")
}

/// Connects to the server at `address`.
pub(crate) fn connect(address: &str) -> io::Result<TcpStream> {
    let mut last = io::Error::new(io::ErrorKind::NotFound, "no such address");
    // A name may stand for several addresses, not all of which answer.
    for candidate in address.to_socket_addrs()? {
        match TcpStream::connect_timeout(&candidate, CONNECT_TIMEOUT) {
            Ok(stream) => {
                stream.set_nodelay(true).ok();
                return Ok(stream);
            }
            Err(error) => last = error,
        }
    }
    Err(last)
}

/// Connects to the server at `address`, asks it, and reads the head of
/// its answer.
pub(crate) fn send(
    address: &str,
    method: &str,
    path: &str,
    body: Option<&str>,
) -> io::Result<Response> {
    ask(connect(address)?, address, method, path, body)
}

/// Asks the server at the other end of `stream`, and reads the head of
/// its answer, which may be long in coming: whoever wants to hang up
/// meanwhile keeps a clone of the connection.
pub(crate) fn ask(
    mut stream: TcpStream,
    address: &str,
    method: &str,
    path: &str,
    body: Option<&str>,
) -> io::Result<Response> {
    let mut head = format!(
        "{method} {path} HTTP/1.1\r\nHost: {address}\r\nAccept: */*\r\nConnection: close\r\n"
    );
    if let Some(body) = body {
        head.push_str(&format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            body.len()
        ));
    }
    head.push_str("\r\n");
    stream.write_all(head.as_bytes())?;
    if let Some(body) = body {
        stream.write_all(body.as_bytes())?;
    }
    stream.flush()?;

    let mut from = BufReader::new(stream);
    let mut line = String::new();
    from.by_ref().take(LONGEST_HEADER).read_line(&mut line)?;
    // "HTTP/1.1 200 OK"
    let status = line
        .split_whitespace()
        .nth(1)
        .and_then(|status| status.parse().ok())
        .filter(|_| line.starts_with("HTTP/"))
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "not an HTTP server"))?;
    let (mut chunked, mut length) = (false, None);
    loop {
        line.clear();
        if from.by_ref().take(LONGEST_HEADER).read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        if name.eq_ignore_ascii_case("transfer-encoding") {
            chunked = value.to_ascii_lowercase().contains("chunked");
        } else if name.eq_ignore_ascii_case("content-length") {
            length = value.parse::<u64>().ok();
        }
    }
    let body = match (chunked, length) {
        (true, _) => Body::Chunked {
            from,
            left: 0,
            done: false,
            started: false,
        },
        (false, Some(length)) => Body::Sized(from.take(length)),
        (false, None) => Body::ToEnd(from),
    };
    Ok(Response {
        status,
        body: BufReader::new(body),
    })
}

/// A server for tests: answers each connection in turn with what `answer`
/// writes, given what was asked.
#[cfg(test)]
pub(crate) mod testing {
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::{TcpListener, TcpStream},
        sync::{Mutex, MutexGuard},
        thread,
    };

    /// Held while a port is being taken, and for as long as one that was
    /// just let go has to stay free: tests run side by side, and a port
    /// one lets go is the next one another is given.
    static PORTS: Mutex<()> = Mutex::new(());

    fn ports() -> MutexGuard<'static, ()> {
        PORTS
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// An address of this machine that nothing listens at, for as long
    /// as what comes with it is kept.
    pub(crate) fn nobody() -> (String, MutexGuard<'static, ()>) {
        let held = ports();
        let free = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = free.local_addr().unwrap().to_string();
        drop(free);
        (address, held)
    }

    /// What a connection asked: its first line, and its body.
    pub(crate) struct Asked {
        pub line: String,
        pub body: String,
    }

    /// Starts a server on a free port of this machine and gives its
    /// address. It runs until the test ends.
    pub(crate) fn serve(answer: impl Fn(&Asked, &mut TcpStream) + Send + 'static) -> String {
        let taking = ports();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        drop(taking);
        let address = listener.local_addr().unwrap().to_string();
        thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else {
                    break;
                };
                let mut from = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                from.read_line(&mut line).unwrap();
                let mut length = 0;
                loop {
                    let mut header = String::new();
                    from.read_line(&mut header).unwrap();
                    if header.trim().is_empty() {
                        break;
                    }
                    if let Some(value) = header.to_ascii_lowercase().strip_prefix("content-length:")
                    {
                        length = value.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; length];
                from.read_exact(&mut body).unwrap();
                let asked = Asked {
                    line: line.trim().to_string(),
                    body: String::from_utf8(body).unwrap(),
                };
                answer(&asked, &mut stream);
                stream.flush().ok();
            }
        });
        address
    }

    /// Writes an answer of a known length.
    pub(crate) fn whole(stream: &mut TcpStream, status: &str, body: &str) {
        write!(
            stream,
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        )
        .ok();
    }

    /// Writes the head of an answer that comes in chunks.
    pub(crate) fn chunked_head(stream: &mut TcpStream) {
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nTransfer-Encoding: chunked\r\n\r\n"
        )
        .ok();
    }

    /// Writes one chunk; an empty one ends the answer.
    pub(crate) fn chunk(stream: &mut TcpStream, text: &str) -> bool {
        let wrote = write!(stream, "{:x}\r\n{text}\r\n", text.len()).and_then(|()| stream.flush());
        wrote.is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::{testing::*, *};

    #[test]
    fn addresses_as_they_are_told() {
        for (told, address) in [
            ("127.0.0.1:11434", "127.0.0.1:11434"),
            ("http://localhost:8080/", "localhost:8080"),
            ("localhost", "localhost:11434"),
            ("0.0.0.0", "127.0.0.1:11434"),
            ("0.0.0.0:9000", "127.0.0.1:9000"),
            (":9000", "127.0.0.1:9000"),
            ("", "127.0.0.1:11434"),
            ("[::1]:9000", "[::1]:9000"),
        ] {
            assert_eq!(super::address(told, 11434), address, "{told}");
        }
    }

    #[test]
    fn an_answer_of_a_known_length() {
        let address = serve(|asked, stream| {
            assert_eq!(asked.line, "GET /api/tags HTTP/1.1");
            whole(stream, "200 OK", "{\"models\":[]}");
        });
        let response = send(&address, "GET", "/api/tags", None).unwrap();
        assert_eq!(response.status, 200);
        assert_eq!(response.text().unwrap(), "{\"models\":[]}");
    }

    #[test]
    fn an_answer_in_chunks_is_read_by_the_line() {
        let address = serve(|asked, stream| {
            assert_eq!(asked.line, "POST /api/chat HTTP/1.1");
            assert_eq!(asked.body, "{\"q\":\"é\"}");
            chunked_head(stream);
            // A line may come in several chunks, and several in one.
            chunk(stream, "{\"a\":");
            chunk(stream, "1}\n{\"b\":2}\n{\"c\"");
            chunk(stream, ":3}\n");
            chunk(stream, "");
        });
        let mut response = send(&address, "POST", "/api/chat", Some("{\"q\":\"é\"}")).unwrap();
        let mut lines = Vec::new();
        let mut line = String::new();
        while response.read_line(&mut line).unwrap() {
            lines.push(line.clone());
        }
        assert_eq!(lines, ["{\"a\":1}", "{\"b\":2}", "{\"c\":3}"]);
    }

    #[test]
    fn an_answer_to_the_end_of_the_connection_and_a_refusal() {
        let address = serve(|_, stream| {
            write!(stream, "HTTP/1.0 404 Not Found\r\n\r\nno such thing").ok();
        });
        let response = send(&address, "GET", "/nothing", None).unwrap();
        assert_eq!(response.status, 404);
        assert_eq!(response.text().unwrap(), "no such thing");
    }

    #[test]
    fn nobody_there() {
        let (address, free) = nobody();
        assert!(send(&address, "GET", "/", None).is_err());
        drop(free);
        let address = serve(|_, stream| {
            write!(stream, "hello, not HTTP\r\n\r\n").ok();
        });
        assert!(send(&address, "GET", "/", None).is_err());
    }

    #[test]
    fn hanging_up_ends_the_reading() {
        let address = serve(|_, stream| {
            chunked_head(stream);
            chunk(stream, "first\n");
            // Then nothing more, for as long as the connection is there.
            let mut rest = [0; 1];
            let _ = stream.read_exact(&mut rest);
        });
        let connection = connect(&address).unwrap();
        let hang_up = connection.try_clone().unwrap();
        let mut response = ask(connection, &address, "POST", "/slow", Some("{}")).unwrap();
        let mut line = String::new();
        assert!(response.read_line(&mut line).unwrap());
        assert_eq!(line, "first");
        hang_up.shutdown(std::net::Shutdown::Both).unwrap();
        // The body was cut short: an error, or nothing more, never a wait.
        assert!(!response.read_line(&mut line).unwrap_or(false));
    }
}
