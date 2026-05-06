//! Server-Sent Events (SSE) stream parser for MCP HTTP transports.

use anyhow::Result;
use tokio_util::bytes::Bytes;
use futures::stream::Stream;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SseEvent {
    pub event: String,
    pub data: String,
    pub id: Option<String>,
}

use eventsource_stream::Eventsource;
use futures::stream::StreamExt;

pub fn parse_sse_stream<S, E>(
    byte_stream: S,
) -> impl Stream<Item = Result<SseEvent>> + Send + 'static
where
    S: Stream<Item = Result<Bytes, E>> + Send + 'static,
    E: std::error::Error + Send + Sync + 'static,
{
    byte_stream.eventsource().map(|res| match res {
        Ok(ev) => Ok(SseEvent {
            event: if ev.event.is_empty() {
                "message".to_string()
            } else {
                ev.event
            },
            data: ev.data,
            id: if ev.id.is_empty() { None } else { Some(ev.id) },
        }),
        Err(e) => Err(anyhow::anyhow!("SSE parse error: {}", e)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::stream::{self, StreamExt};

    fn bytes_stream(input: &[u8]) -> impl Stream<Item = Result<Bytes, std::io::Error>> {
        let chunk = Bytes::copy_from_slice(input);
        stream::iter(vec![Ok::<Bytes, std::io::Error>(chunk)])
    }

    #[tokio::test]
    async fn parse_simple_event() {
        let input = b"data: hello\n\n";
        let mut events = Box::pin(parse_sse_stream(bytes_stream(input)));
        let evt = events.next().await.unwrap().unwrap();
        assert_eq!(evt.event, "message");
        assert_eq!(evt.data, "hello");
        assert_eq!(evt.id, None);
        assert!(events.next().await.is_none(), "stream should be exhausted");
    }

    #[tokio::test]
    async fn parse_multiline_data() {
        let input = b"data: line1\ndata: line2\ndata: line3\n\n";
        let mut events = Box::pin(parse_sse_stream(bytes_stream(input)));
        let evt = events.next().await.unwrap().unwrap();
        assert_eq!(evt.data, "line1\nline2\nline3");
    }

    #[tokio::test]
    async fn parse_chunked_split_mid_line() {
        let chunks: Vec<Result<Bytes, std::io::Error>> = vec![
            Ok(Bytes::from_static(b"data: hel")),
            Ok(Bytes::from_static(b"lo wor")),
            Ok(Bytes::from_static(b"ld\n\n")),
        ];
        let stream = stream::iter(chunks);
        let mut events = Box::pin(parse_sse_stream(stream));
        let evt = events.next().await.unwrap().unwrap();
        assert_eq!(evt.data, "hello world");
    }

    #[tokio::test]
    async fn parse_chunked_split_mid_utf8() {
        let chunks: Vec<Result<Bytes, std::io::Error>> = vec![
            Ok(Bytes::from_static(b"data: \xe4\xbd")),
            Ok(Bytes::from_static(b"\xa0\xe5\xa5\xbd\n\n")),
        ];
        let stream = stream::iter(chunks);
        let mut events = Box::pin(parse_sse_stream(stream));
        let evt = events.next().await.unwrap().unwrap();
        assert_eq!(evt.data, "你好");
    }

    #[tokio::test]
    async fn parse_unknown_field_ignored() {
        let input = b": this is a comment\nfoo: bar\nevent: ping\ndata: ok\n\n";
        let mut events = Box::pin(parse_sse_stream(bytes_stream(input)));
        let evt = events.next().await.unwrap().unwrap();
        assert_eq!(evt.event, "ping");
        assert_eq!(evt.data, "ok");
    }
}
