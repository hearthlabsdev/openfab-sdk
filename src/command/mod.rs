#![allow(dead_code)]
use crate::models::DeviceOrm;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::fmt;
use thiserror::Error;
use url::Url;
use uuid::Uuid;
use tokio::io::{AsyncRead, AsyncWrite, AsyncReadExt, AsyncWriteExt};
use std::str::FromStr;

use crate::Configuration;
use crate::models::DriverMeta;
use crate::models::LibraryOrm;

#[derive(Debug, Clone)]
pub struct InnerError {
    /// represents a protocol name such as HTTP, IPP, or any other transport protocol associated with the error.
    pub protocol: Option<String>,
    pub error_code: u32,
    pub description: String,
}

impl fmt::Display for InnerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Protocol: {:?}, Error code: {}, Description: {}",
            self.protocol, self.error_code, self.description
        )
    }
}

#[derive(Debug, Error)]
#[error("Command error: {0}")]
pub enum CommandError {
    #[error("Missing parent ID")]
    MissingParentId,

    #[error("Missing unique ID")]
    MissingUniqueId,

    #[error("Invalid URL: {0}")]
    InvalidUrl(#[from] url::ParseError),

    #[error("Invalid route: {0}")]
    InvalidRoute(String),

    #[error("Serialization error: {0}")]
    SerializationError(InnerError),

    #[error("Deserialization error: {0}")]
    DeserializationError(InnerError),

    #[error("Transport error: {0}")]
    TransportError(InnerError),
}

impl CommandError {
    pub fn from_serialization_error<E: std::fmt::Display>(err: E) -> Self {
        CommandError::SerializationError(InnerError {
            protocol: None,
            error_code: 0,
            description: err.to_string(),
        })
    }

    pub fn from_deserialization_error<E: std::fmt::Display>(err: E) -> Self {
        CommandError::DeserializationError(InnerError {
            protocol: None,
            error_code: 0,
            description: err.to_string(),
        })
    }
}

#[cfg(feature = "api")]
impl From<reqwest::Error> for CommandError {
    fn from(err: reqwest::Error) -> Self {
        let error_code = err.status().map(|s| s.as_u16() as u32).unwrap_or(0);
        CommandError::TransportError(InnerError {
            protocol: Some("HTTP".to_string()),
            error_code,
            description: err.to_string(),
        })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CommandHeader {
    pub resource: ResourceEnum,
    pub mode: ModeEnum,
}

pub trait WireFormat: Sized {
    type Inner: Payload;
    type Generic: Payload;
    fn encode(self, header: &CommandHeader) -> Result<Vec<u8>, CommandError>;
    fn decode(data: &[u8]) -> Result<(Self, CommandHeader), CommandError>;
    fn inspect_header(data: &[u8]) -> Result<CommandHeader, CommandError>;
    fn into_inner(self) -> Self::Inner;
    fn into_generic(self) -> Self::Generic;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Json<T>(pub T);

impl<T: Payload> Payload for Json<T> {
    type Output = T::Output;
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct JsonPayload<T> { header: CommandHeader, pub inner: T }

impl<T: Serialize + DeserializeOwned + Payload> WireFormat for Json<T> {
    type Inner = T;
    type Generic = serde_json::Value;
    fn encode(self, header: &CommandHeader) -> Result<Vec<u8>, CommandError> {
        let payload = JsonPayload { header: header.clone(), inner: self.0 };
        serde_json::to_vec(&payload).map_err(|e| {
            CommandError::SerializationError(InnerError {
                protocol: None,
                error_code: 0,
                description: e.to_string(),
            })
        })
    }

    fn decode(data: &[u8]) -> Result<(Self, CommandHeader), CommandError> {
        let payload = serde_json::from_slice::<JsonPayload<T>>(data)
            .map_err(|e| CommandError::from_deserialization_error(e))?;
        Ok((Self(payload.inner), payload.header))
    }
    fn inspect_header(data: &[u8]) -> Result<CommandHeader, CommandError> {
        serde_json::from_slice::<JsonPayload<serde_json::Value>>(data)
            .map(|payload| payload.header)
            .map_err(|e| CommandError::from_deserialization_error(e))
    }

    fn into_inner(self) -> Self::Inner {
        self.0
    }
    fn into_generic(self) -> Self::Generic {
        serde_json::to_value(&self.0).unwrap_or_default()
    }
}

#[async_trait::async_trait]
pub trait TransportClient<RT: ResourceType + 'static, MT: ModeType + 'static, P: Payload> {
    type Format: WireFormat;
    async fn send(&mut self, command: Command<RT, MT, P>) -> Result<P::Output, CommandError>;
}

#[cfg(feature = "api")]
#[async_trait::async_trait]
impl<RT: ResourceType + 'static, MT: ModeType + 'static, P: Payload + std::marker::Send>
    TransportClient<RT, MT, P> for reqwest::Client
{
    type Format = Json<TypedCommand<P>>;
    async fn send(&mut self, command: Command<RT, MT, P>) -> Result<P::Output, CommandError> {
        let base = Url::parse("http://localhost").map_err(|e| CommandError::TransportError(InnerError {
            protocol: Some("HTTP".to_string()),
            error_code: 0,
            description: e.to_string(),
        }))?;
        let request = match &Command::<RT, MT, P>::operation().mode {
            ModeEnum::Create => {
                let url = command.route(&base)?;
                log::info!("Sending POST request to URL: {}", url);
                self.request(reqwest::Method::POST, url)
            },
            ModeEnum::List => {
                let url = command.route(&base)?;
                log::info!("Sending GET request to URL: {}", url);
                self.request(reqwest::Method::GET, url)
            },
            ModeEnum::Get => {
                let url = command.route(&base)?;
                log::info!("Sending GET request to URL: {}", url);
                self.request(reqwest::Method::GET, url)
            },
            ModeEnum::Update => {
                let url = command.route(&base)?;
                log::info!("Sending PUT request to URL: {}", url);
                self.request(reqwest::Method::PUT, url)
            },
            ModeEnum::Delete => {
                let url = command.route(&base)?;
                log::info!("Sending DELETE request to URL: {}", url);
                self.request(reqwest::Method::DELETE, url)
            },
            ModeEnum::GetStatus => {
                let url = command.route(&base)?;
                log::info!("Sending GET request to URL: {}", url);
                self.request(reqwest::Method::GET, url)
            },
            ModeEnum::UpdateStatus => {
                let url = command.route(&base)?;
                log::info!("Sending PUT request to URL: {}", url);
                self.request(reqwest::Method::PUT, url)
            }
        };
        let response = request.send().await.map_err(|e| {
            CommandError::TransportError(InnerError {
                protocol: Some("HTTP".to_string()),
                error_code: 0,
                description: e.to_string(),
            })
        })?;
        let json = response
            .json::<P::Output>()
            .await
            .map_err(|e| CommandError::from_deserialization_error(e))?;
        Ok(json)
    }
}

#[cfg(feature = "api")]
#[async_trait::async_trait]
impl<RT: ResourceType + 'static, MT: ModeType + 'static, P: Payload + std::marker::Send>
    TransportClient<RT, MT, P> for Configuration
{
    type Format = Json<TypedCommand<P>>;
    async fn send(&mut self, command: Command<RT, MT, P>) -> Result<P::Output, CommandError> {
        let base = Url::parse(&self.base_path).map_err(|e| CommandError::TransportError(InnerError {
            protocol: Some("HTTP".to_string()),
            error_code: 0,
            description: e.to_string(),
        }))?;
        log::info!("url: {}", base);
        let request = match &Command::<RT, MT, P>::operation().mode {
            ModeEnum::Create => {
                let url = command.route(&base)?;
                log::info!("Sending POST request to URL: {}", url);
                self.request(reqwest::Method::POST, url)
            },
            ModeEnum::List => {
                let url = command.route(&base)?;
                log::info!("Sending GET request to URL: {}", url);
                self.request(reqwest::Method::GET, url)
            },
            ModeEnum::Get => {
                let url = command.route(&base)?;
                log::info!("Sending GET request to URL: {}", url);
                self.request(reqwest::Method::GET, url)
            },
            ModeEnum::Update => {
                let url = command.route(&base)?;
                log::info!("Sending PUT request to URL: {}", url);
                self.request(reqwest::Method::PUT, url)
            },
            ModeEnum::Delete => {
                let url = command.route(&base)?;
                log::info!("Sending DELETE request to URL: {}", url);
                self.request(reqwest::Method::DELETE, url)
            },
            ModeEnum::GetStatus => {
                let url = command.route(&base)?;
                log::info!("Sending GET request to URL: {}", url);
                self.request(reqwest::Method::GET, url)
            },
            ModeEnum::UpdateStatus => {
                let url = command.route(&base)?;
                log::info!("Sending PUT request to URL: {}", url);
                self.request(reqwest::Method::PUT, url)
            }
        };
        self.execute(request).await.map_err(|e| {
            CommandError::TransportError(InnerError {
                protocol: Some("HTTP".to_string()),
                error_code: 0,
                description: e.to_string(),
            })
        })
    }
}

#[cfg(feature = "wasi")]
pub struct WasiTcp {
    socket: wasip3::sockets::types::TcpSocket,
}

#[cfg(feature = "wasi")]
impl<F: WireFormat<Inner = P>, P: Payload, RT: ResourceType + 'static, MT: Metadata + 'static, P: Payload + 'static> TransportClient<RT, MT, P> for WasiTcp {
    type Format = F;
    async fn send(&mut self, command: Command<RT, MT, P>) -> Result<P::Output, CommandError> {

    }
}

pub trait CommandProcessor<P: Payload> {
    type CommandType;
    fn process(&self, command: Self::CommandType) -> Result<P::Output, CommandError>;
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[doc(hidden)]
pub enum ModeEnum {
    Create = 0,
    List = 1,
    Get = 2,
    Update = 3,
    Delete = 4,
    GetStatus = 5,
    UpdateStatus = 6
}

/// how numeric values are determined:
/// The numeric values for each resource are determined based on a hierarchical categorization:
/// - Device-related resources start from 0x00.
/// - Queue-related resources start from 0x10.
/// - Library-related resources start from 0x20.
/// Each subsequent resource within a category increments the value by 1.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[doc(hidden)]
pub enum ResourceEnum {
    
    Device = 0x00,
    DeviceEvents = 0x01,
    DeviceFiles = 0x02,
    DeviceConfiguration = 0x03,
    DeviceLogs = 0x04,
    DeviceGroups = 0x05,
    DeviceCapabilities = 0x06,

    Queue = 0x10,
    Job = 0x11,

    Library = 0x20,
    Asset = 0x21,

    Material = 0x30,
    Filament = 0x31,
    FilamentSize = 0x311,

    Resin = 0x32,
    ResinColor = 0x321,

    DeviceDriver = 0x40,
}

impl FromStr for ResourceEnum {
    type Err = ();
    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "device" => Ok(ResourceEnum::Device),
            "devices/events" => Ok(ResourceEnum::DeviceEvents),
            "devices/files" => Ok(ResourceEnum::DeviceFiles),
            "devices/configuration" => Ok(ResourceEnum::DeviceConfiguration),
            "devices/logs" => Ok(ResourceEnum::DeviceLogs),
            "devices/groups" => Ok(ResourceEnum::DeviceGroups),
            "devices/capabilities" => Ok(ResourceEnum::DeviceCapabilities),
            "queue" => Ok(ResourceEnum::Queue),
            "jobs" => Ok(ResourceEnum::Job),
            "library" => Ok(ResourceEnum::Library),
            "library/assets" => Ok(ResourceEnum::Asset),
            "materials" => Ok(ResourceEnum::Material),
            "materials/filaments" => Ok(ResourceEnum::Filament),
            "materials/filaments/sizes" => Ok(ResourceEnum::FilamentSize),
            "materials/resins" => Ok(ResourceEnum::Resin),
            "materials/resins/colors" => Ok(ResourceEnum::ResinColor),
            _ => Err(()),
        }
    }
}

impl ResourceEnum {
    fn parse_route(&self, _parts: &[&str], url: &Url) -> Result<ParsedRoute, CommandError> {
        unimplemented!("Route parsing for resource {:?} with URL: {}", self, url)
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct Operation {
    pub resource: ResourceEnum,
    pub mode: ModeEnum,
}

impl Operation {
    pub fn new(resource: ResourceEnum, mode: ModeEnum) -> Self {
        Self { resource, mode }
    }

    pub fn as_u16(&self) -> u32 {
        ((self.resource as u32) << 8) | (self.mode as u32)
    }

    pub fn from_u16(value: u32) -> Result<Self, ()> {
        let resource = ((value >> 8) & 0xFF) as u32;
        let mode = (value & 0xFF) as u32;
        let resource_enum = match resource {
            0x00 => ResourceEnum::Device,
            0x01 => ResourceEnum::DeviceEvents,
            0x02 => ResourceEnum::DeviceFiles,
            0x03 => ResourceEnum::DeviceConfiguration,
            0x04 => ResourceEnum::DeviceLogs,
            0x05 => ResourceEnum::DeviceGroups,
            0x10 => ResourceEnum::Queue,
            0x11 => ResourceEnum::Job,
            0x20 => ResourceEnum::Library,
            0x21 => ResourceEnum::Asset,
            0x30 => ResourceEnum::Material,
            0x31 => ResourceEnum::Filament,
            0x32 => ResourceEnum::Resin,
            0x311 => ResourceEnum::FilamentSize,
            0x321 => ResourceEnum::ResinColor,
            _ => return Err(()),
        };
        let mode_enum = ModeEnum::try_from(mode).map_err(|_| ())?;
        Ok(Self::new(resource_enum, mode_enum))
    }
}

impl TryFrom<u32> for ModeEnum {
    type Error = ();
    fn try_from(value: u32) -> Result<Self, Self::Error> {
        match value {
            0 => Ok(ModeEnum::Create),
            1 => Ok(ModeEnum::List),
            2 => Ok(ModeEnum::Get),
            3 => Ok(ModeEnum::Update),
            4 => Ok(ModeEnum::Delete),
            _ => Err(()),
        }
    }
}

// ==========================================
// Generic Marker Traits & ZSTs
// ==========================================

pub trait ResourceType: std::marker::Send {
    const RESOURCE: ResourceEnum;
    fn route() -> &'static str;
}

pub trait ModeType: std::marker::Send {
    const MODE: ModeEnum;
    fn route() -> &'static str;
}

// Resource Markers
#[doc(hidden)]
pub struct Device;
impl ResourceType for Device {
    const RESOURCE: ResourceEnum = ResourceEnum::Device;
    fn route() -> &'static str {
        "/devices"
    }
}

#[doc(hidden)]
pub struct DeviceFiles;
impl ResourceType for DeviceFiles {
    const RESOURCE: ResourceEnum = ResourceEnum::DeviceFiles;
    fn route() -> &'static str {
        "/devices/<uid>/files"
    }
}

#[doc(hidden)]
pub struct DeviceEvents;
impl ResourceType for DeviceEvents {
    const RESOURCE: ResourceEnum = ResourceEnum::DeviceEvents;
    fn route() -> &'static str {
        "/devices/<uid>/events"
    }
}

#[doc(hidden)]
pub struct DeviceDriver;
impl ResourceType for DeviceDriver {
    const RESOURCE: ResourceEnum = ResourceEnum::DeviceDriver;
    fn route() -> &'static str {
        "/devices/drivers/"
    }
}

#[doc(hidden)]
pub struct Library;
impl ResourceType for Library {
    const RESOURCE: ResourceEnum = ResourceEnum::Library;
    fn route() -> &'static str {
        "/libraries"
    }
}

// Mode Markers
struct Create;
impl ModeType for Create {
    const MODE: ModeEnum = ModeEnum::Create;
    fn route() -> &'static str {
        "/create"
    }
}

#[doc(hidden)]
pub struct List;
impl ModeType for List {
    const MODE: ModeEnum = ModeEnum::List;
    fn route() -> &'static str {
        "/list"
    }
}

struct Get;
impl ModeType for Get {
    const MODE: ModeEnum = ModeEnum::Get;
    fn route() -> &'static str {
        "/<uid>/info"
    }
}

struct Update;
impl ModeType for Update {
    const MODE: ModeEnum = ModeEnum::Update;
    fn route() -> &'static str {
        "/<uid>/update"
    }
}

struct GetStatus;
impl ModeType for GetStatus {
    const MODE: ModeEnum = ModeEnum::GetStatus;
    fn route() -> &'static str {
        "/<uid>/status"
    }
}

struct UpdateStatus;
impl ModeType for UpdateStatus {
    const MODE: ModeEnum = ModeEnum::UpdateStatus;
    fn route() -> &'static str {
        "/<uid>/status"
    }
}

struct Delete;
impl ModeType for Delete {
    const MODE: ModeEnum = ModeEnum::Delete;
    fn route() -> &'static str {
        "/<uid>/delete"
    }
}

// ==========================================
// Payload & Command Structs
// ==========================================

pub trait Payload: Serialize + for<'de> Deserialize<'de> + 'static + std::marker::Send {
    type Output: for<'de> Deserialize<'de> + 'static;
    fn parent_id(&self) -> Option<Uuid> {
        None
    }
    fn unique_id(&self) -> Option<Uuid> {
        None
    }
}

impl Payload for serde_json::Value {
    type Output = serde_json::Value;

    fn parent_id(&self) -> Option<Uuid> {
        self.get("pid").and_then(|v| v.as_str()).and_then(|s| Uuid::parse_str(s).ok())
    }
    fn unique_id(&self) -> Option<Uuid> {
        self.get("uid").and_then(|v| v.as_str()).and_then(|s| Uuid::parse_str(s).ok())
    }
}

pub struct ParsedRoute {
    pub resource: ResourceEnum,
    pub mode: ModeEnum,
    pub parent_id: Option<Uuid>,
    pub unique_id: Option<Uuid>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct TypedCommand<P> {
    pub payload: P,
    pub resource: ResourceEnum,
    pub mode: ModeEnum,
}

impl<P: Payload> Payload for TypedCommand<P> {
    type Output = P::Output;
    fn parent_id(&self) -> Option<Uuid> {
        self.payload.parent_id()
    }
    fn unique_id(&self) -> Option<Uuid> {
        self.payload.unique_id()
    }
}

impl<WF: WireFormat> TypedCommand<WF> {
    pub fn decode_generic(data: &[u8]) -> Result<TypedCommand<WF::Generic>, CommandError> {
        let (payload, header) = WF::decode(data)?;
        Ok(TypedCommand::new(payload.into_generic(), header.resource, header.mode))
    }
    pub fn decode_specific<R: ResourceType, M: ModeType>(data: &[u8]) -> Result<Command<R, M, impl Payload>, CommandError> {
        let header = WF::inspect_header(data)?;
        if header.resource != R::RESOURCE || header.mode != M::MODE {
            return Err(CommandError::InvalidRoute(format!(
                "Expected resource: {:?}, mode: {:?}, got resource: {:?}, mode: {:?}",
                R::RESOURCE,
                M::MODE,
                header.resource,
                header.mode
            )));
        }
        let (payload, _) = WF::decode(data)?;
        Ok(Command::new(payload.into_inner()))
    }
}

impl<P: Payload> TypedCommand<P> {
    pub fn new(payload: P, resource: ResourceEnum, mode: ModeEnum) -> Self {
        Self {
            payload,
            resource,
            mode,
        }
    }

    pub fn parse_route(url: &Url) -> Result<ParsedRoute, CommandError> {
        if let Some(route) = url.path().strip_prefix("/api/") {
            // Here we would parse the URL to extract the resource and mode, as well as any IDs
            // For now, we just log the path for debugging purposes
            log::info!("Parsing route: {}", url.path());
            let parts = route.split('/').collect::<Vec<_>>();
            match parts.get(0) {
                Some(val) => {
                    let resource = match ResourceEnum::from_str(val) {
                        Ok(res) => res,
                        Err(_) => return Err(CommandError::InvalidRoute(url.to_string())),
                    };
                    return resource.parse_route(&parts[1..], url);
                },
                None => return Err(CommandError::InvalidRoute(url.to_string())),
            }
        }else{
            return Err(CommandError::InvalidRoute(url.to_string()));
        }
    }
}

impl<R: ResourceType, M: ModeType, P: Payload> From<Command<R, M, P>> for TypedCommand<P> {
    fn from(cmd: Command<R, M, P>) -> Self {
        Self {
            payload: cmd.payload,
            resource: R::RESOURCE,
            mode: M::MODE,
        }
    }
}

impl<R: ResourceType, M: ModeType, P: Payload> TryFrom<TypedCommand<P>> for Command<R, M, P> {
    type Error = CommandError;

    fn try_from(cmd: TypedCommand<P>) -> Result<Self, Self::Error> {
        if cmd.resource != R::RESOURCE || cmd.mode != M::MODE {
            return Err(CommandError::InvalidRoute(format!(
                "Expected resource: {:?}, mode: {:?}, got resource: {:?}, mode: {:?}",
                R::RESOURCE,
                M::MODE,
                cmd.resource,
                cmd.mode
            )));
        }
        Ok(Command::new(cmd.payload))
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct Command<R, M, P> {
    pub payload: P,
    #[serde(skip)]
    _marker: std::marker::PhantomData<(R, M)>,
}

impl<R: ResourceType, M: ModeType, P: Payload> Command<R, M, P> {
    #[doc(hidden)]
    #[inline]
    pub fn new(payload: P) -> Self {
        Self {
            payload: payload.into(),
            _marker: std::marker::PhantomData,
        }
    }

    pub fn create<T: Into<P>>(payload: T) -> Self {
        Self::new(payload.into())
    }

    pub fn operation() -> Operation {
        Operation::new(R::RESOURCE, M::MODE)
    }

    pub fn route(&self, base: &Url) -> Result<Url, CommandError> {
        let base_route = format!("/api/{}{}", R::route(), M::route());
        log::info!("base_route: {}", base_route);
        let route = match base_route.contains("<uid>") {
            true => base_route.replace(
                "<uid>",
                &self
                    .payload
                    .unique_id()
                    .ok_or(CommandError::MissingUniqueId)?
                    .to_string(),
            ),
            false => base_route,
        };
        let route = match route.contains("<pid>") {
            true => route.replace(
                "<pid>",
                &self
                    .payload
                    .parent_id()
                    .ok_or(CommandError::MissingParentId)?
                    .to_string(),
            ),
            false => route,
        };
        Ok(base.join(&route)?)
    }
}

impl<R: ResourceType + 'static, M: ModeType + 'static, P: Payload> Command<R, M, P> {
    pub async fn run(
        self,
        client: &mut impl TransportClient<R, M, P>,
    ) -> Result<P::Output, CommandError>
    where
        for<'de> P::Output: Deserialize<'de> + 'static,
    {
        client.send(self).await
    }
}

// ==========================================
// Example Usage & Type Aliases
// ==========================================

#[doc(hidden)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListDevicesPayload {
    pub group: Option<Uuid>,
}

#[doc(hidden)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ListPayload<O: Deserialize<'static>> {
    pub parent: Option<Uuid>,
    output: std::marker::PhantomData<O>,
}

impl From<Option<Uuid>> for ListDevicesPayload {
    fn from(group: Option<Uuid>) -> Self {
        Self { group }
    }
}

impl From<Uuid> for ListDevicesPayload {
    fn from(group: Uuid) -> Self {
        Self { group: Some(group) }
    }
}

impl Payload for ListDevicesPayload {
    type Output = Vec<DeviceOrm>;
    fn parent_id(&self) -> Option<Uuid> {
        self.group
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GetPayload<O> {
    _output: std::marker::PhantomData<O>,
    pub uid: Uuid,
}

#[doc(hidden)]
impl<O> GetPayload<O> {
    pub fn new(uid: Uuid) -> Self {
        Self {
            _output: std::marker::PhantomData,
            uid,
        }
    }
}

impl<O> From<Uuid> for GetPayload<O> {
    fn from(uid: Uuid) -> Self {
        Self::new(uid)
    }
}

impl<O: for<'de> Deserialize<'de> + 'static + Send> Payload for GetPayload<O> {
    type Output = O;
    fn unique_id(&self) -> Option<Uuid> {
        Some(self.uid)
    }
}

#[doc(hidden)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ParentGetPayload {
    pub pid: Uuid,
    pub uid: Uuid,
}

impl Payload for ParentGetPayload {
    type Output = DeviceOrm;
    fn parent_id(&self) -> Option<Uuid> {
        Some(self.pid)
    }
    fn unique_id(&self) -> Option<Uuid> {
        Some(self.uid)
    }
}

#[doc(hidden)]
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GetBySlug {
    pub slug: String,
}

impl From<String> for GetBySlug {
    fn from(slug: String) -> Self {
        Self { slug }
    }
}

impl From<&str> for GetBySlug {
    fn from(slug: &str) -> Self {
        Self { slug: slug.to_string() }
    }
}

impl Payload for GetBySlug {
    type Output = DriverMeta;
    fn unique_id(&self) -> Option<Uuid> {
        None
    }
}


/// placeholder struct representing the status of a device, this is a placeholder until status is moved into this crate.

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceStatus {}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceStatusUpdate {
    pub uid: Uuid,
    pub status: DeviceStatus,
}
impl Payload for DeviceStatusUpdate {
    type Output = DeviceStatus;
    fn unique_id(&self) -> Option<Uuid> {
        Some(self.uid)
    }
}

/// Type alias completely determining the operation statically
pub type ListDevices = Command<Device, List, ListDevicesPayload>;
pub type GetDevice = Command<Device, Get, GetPayload<DeviceOrm>>;
pub type DeleteDevice = Command<Device, Delete, GetPayload<DeviceOrm>>;
pub type GetDeviceDriver = Command<DeviceDriver, Get, GetBySlug>;

pub type GetDeviceStatus = Command<Device, GetStatus, GetPayload<DeviceStatus>>;
pub type UpdateDeviceStatus = Command<Device, UpdateStatus, DeviceStatusUpdate>;

pub type GetLibrary = Command<Library, Get, GetPayload<LibraryOrm>>;
pub type DeleteLibrary = Command<Library, Delete, GetPayload<LibraryOrm>>;