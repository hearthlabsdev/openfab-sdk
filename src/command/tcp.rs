use serde::de::DeserializeOwned;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use crate::command::{CommandError, InnerError, TransportClient, Command, ResourceType, ModeType, Payload, TypedCommand, MessagePack, WireFormat};
use serde::Serialize;
use std::convert::TryInto;


/// A wrapper type for serializing and deserializing data using the MessagePack format. This type implements the `WireFormat` trait, allowing it to be used with transport clients that support MessagePack encoding and decoding.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MessagePack<T>(pub T);

impl<T: Serialize + DeserializeOwned> WireFormat for MessagePack<T> {
    fn encode(&self) -> Result<Vec<u8>, CommandError> {
        rmp_serde::to_vec(&self.0).map_err(|e| CommandError::SerializationError(InnerError {
            protocol: Some("MessagePack".to_string()),
            error_code: 0,
            description: e.to_string(),
        }))
    }

    fn decode(data: &[u8]) -> Result<Self, CommandError> {
        rmp_serde::from_slice(data)
            .map(|inner| Self(inner))
            .map_err(|e| CommandError::from_deserialization_error(e))
    }
}


pub struct TcpCommand<T: AsyncRead + AsyncWrite + Unpin, const MAX_FRAME_BYTES: usize> {
    stream: T,
}

impl<T: AsyncRead + AsyncWrite + Unpin, const MAX_FRAME_BYTES: usize> TcpCommand<T, MAX_FRAME_BYTES> {
    pub fn new(stream: T) -> Self {
        Self {
            stream,
            max_frame_bytes: MAX_FRAME_BYTES,
        }
    }
}

async fn write_frame<W: AsyncWrite + Unpin>(
    writer: &mut W,
    payload: &[u8],
    max_frame_bytes: usize,
) -> Result<(), CommandError> {
    let len: u32 = payload.len().try_into().map_err(|_| {
        CommandError::SerializationError(InnerError {
            protocol: Some("TCP".to_string()),
            error_code: 0,
            description: format!("payload size {} exceeds u32::MAX", payload.len()),
        })
    })?;

    if (len as usize) > max_frame_bytes {
        return Err(CommandError::SerializationError(InnerError {
            protocol: Some("TCP".to_string()),
            error_code: 0,
            description: format!(
                "payload size {} exceeds max frame size {}",
                len, max_frame_bytes
            ),
        }));
    }

    writer.write_all(&len.to_be_bytes()).await.map_err(|e| {
        CommandError::TransportError(InnerError {
            protocol: Some("TCP".to_string()),
            error_code: 0,
            description: e.to_string(),
        })
    })?;

    writer.write_all(payload).await.map_err(|e| {
        CommandError::TransportError(InnerError {
            protocol: Some("TCP".to_string()),
            error_code: 0,
            description: e.to_string(),
        })
    })?;

    writer.flush().await.map_err(|e| {
        CommandError::TransportError(InnerError {
            protocol: Some("TCP".to_string()),
            error_code: 0,
            description: e.to_string(),
        })
    })?;

    Ok(())
}

async fn read_frame<R: AsyncRead + Unpin>(
    reader: &mut R,
    max_frame_bytes: usize,
) -> Result<Vec<u8>, CommandError> {
    let mut len_buf = [0u8; 4];
    reader.read_exact(&mut len_buf).await.map_err(|e| {
        CommandError::TransportError(InnerError {
            protocol: Some("TCP".to_string()),
            error_code: 0,
            description: e.to_string(),
        })
    })?;

    let len = u32::from_be_bytes(len_buf) as usize;
    if len > max_frame_bytes {
        return Err(CommandError::TransportError(InnerError {
            protocol: Some("TCP".to_string()),
            error_code: 0,
            description: format!(
                "incoming frame size {} exceeds max frame size {}",
                len, max_frame_bytes
            ),
        }));
    }

    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf).await.map_err(|e| {
        CommandError::TransportError(InnerError {
            protocol: Some("TCP".to_string()),
            error_code: 0,
            description: e.to_string(),
        })
    })?;

    Ok(buf)
}

#[async_trait::async_trait]
impl<
        R: ResourceType + 'static,
        MT: ModeType + 'static,
        P: Payload + Send,
        T: AsyncRead + AsyncWrite + Unpin + Send,
    > TransportClient<R, MT, P> for TcpCommand<T, MAX_FRAME_BYTES>
where
    P::Output: DeserializeOwned + Send,
{
    type Format = MessagePack<TypedCommand<P>>;

    async fn send(&mut self, command: Command<R, MT, P>) -> Result<P::Output, CommandError> {
        let typed_command: TypedCommand<P> = command.into();
        let request_bytes = MessagePack(typed_command).encode()?;

        write_frame(&mut self.stream, &request_bytes, self.max_frame_bytes).await?;
        let response_bytes = read_frame(&mut self.stream, self.max_frame_bytes).await?;

        let MessagePack(output): MessagePack<P::Output> =
            MessagePack::<P::Output>::decode(&response_bytes)?;

        Ok(output)
    }
}