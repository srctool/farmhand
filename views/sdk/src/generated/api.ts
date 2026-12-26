// SPDX-License-Identifier: Apache-2.0
// Copyright (C) 2026 Croft contributors

// Plugin API v0 types, generated from crates/croft-protocol/schema/api/*.json.
// Do not edit: run `pnpm --filter @srctool/sprout generate` and commit the result.
// CI fails when this file is stale.

/**
 * How a string stands for bytes: utf8 text or base64.
 * 
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "Encoding".
 */
export type Encoding = ("utf8" | "base64")
/**
 * Any JSON value.
 * 
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "Json".
 */
export type Json = unknown
/**
 * A device id; local unless a remote project (ADR-58).
 * 
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "DeviceId".
 */
export type DeviceId = string
/**
 * A field id.
 * 
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "FieldId".
 */
export type FieldId = string
/**
 * A resource address: croft://<device>/<project>/<path>, with the local device implied (ADR-58). Views never see OS paths.
 * 
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "Uri".
 */
export type Uri = string
/**
 * A sprout id, for example srctool.bloom.
 * 
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "SproutId".
 */
export type SproutId = string
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "FsEntryKind".
 */
export type FsEntryKind = ("file" | "dir" | "symlink")
/**
 * grid is 320 px and carousel 1600 px on the long edge. An image already smaller is not enlarged.
 * 
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "FsImageSize".
 */
export type FsImageSize = ("grid" | "carousel")
/**
 * A JSON-RPC request id or a progress token: an integer or a string.
 * 
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "Id".
 */
export type Id = (number | string)
/**
 * The result of a method that returns nothing.
 * 
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "Null".
 */
export type Null = null
/**
 * A project id.
 * 
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "ProjectId".
 */
export type ProjectId = string

/**
 * Binary data sent as text.
 * 
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "Bytes".
 */
export interface Bytes {
data: string
encoding: Encoding
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "ClipboardItem".
 */
export interface ClipboardItem {
/**
 * The content: text for text types.
 */
data: string
/**
 * A MIME type; text/plain at first.
 */
type: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "ClipboardReadParams".
 */
export interface ClipboardReadParams {
/**
 * The MIME types wanted, in order of preference.
 * 
 * @minItems 1
 */
types: [string, ...(string)[]]
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "ClipboardReadResult".
 */
export interface ClipboardReadResult {
/**
 * The content for the wanted types that the clipboard holds; empty when none.
 */
items: ClipboardItem[]
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "ClipboardWriteParams".
 */
export interface ClipboardWriteParams {
/**
 * @minItems 1
 */
items: [ClipboardItem, ...(ClipboardItem)[]]
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "CommandsExecuteParams".
 */
export interface CommandsExecuteParams {
args?: Json
id: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "CommandsRegisterParams".
 */
export interface CommandsRegisterParams {
id: string
title: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "CompanionsViewParams".
 */
export interface CompanionsViewParams {
viewId: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "EventsEventParams".
 */
export interface EventsEventParams {
payload: Json
topic: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "EventsFieldPayload".
 */
export interface EventsFieldPayload {
fieldId: FieldId
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "EventsFsChangedPayload".
 */
export interface EventsFsChangedPayload {
kind: ("created" | "modified" | "removed" | "renamed")
paths: Uri[]
root: Uri
}
/**
 * After an overflow or a wake: forget what you know under root and read it again.
 * 
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "EventsFsRescanPayload".
 */
export interface EventsFsRescanPayload {
root: Uri
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "EventsKeymapPayload".
 */
export interface EventsKeymapPayload {
/**
 * Command id to its keys, for the sprout's commands.
 */
bindings: {
[k: string]: string[]
}
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "EventsSproutPayload".
 */
export interface EventsSproutPayload {
sproutId: SproutId
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "EventsThemePayload".
 */
export interface EventsThemePayload {
tokens: {
[k: string]: string
}
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "EventsTopicParams".
 */
export interface EventsTopicParams {
topic: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "FsChangedParams".
 */
export interface FsChangedParams {
kind: ("created" | "modified" | "removed" | "renamed")
paths: Uri[]
root: Uri
watchId: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "FsEntry".
 */
export interface FsEntry {
kind: FsEntryKind
name: string
size?: number
uri: Uri
}
/**
 * A version asked for with fs.imageUrl (and answered pending) is ready.
 * 
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "FsImageReadyParams".
 */
export interface FsImageReadyParams {
size: FsImageSize
uri: Uri
url: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "FsImageUrlParams".
 */
export interface FsImageUrlParams {
size: FsImageSize
uri: Uri
}
/**
 * ready: url is on the sprout's own origin (sprout://<id>/.croft/stream/<token>), for an <img>; the token is as fsStreamUrl's. pending: Croft is making the version in the background (a call for it moves it to the front of the queue) and sends fs.imageReady when it is done. failed: the file isn't a JPEG, PNG or WebP Croft can read, or is too large to decode; the call is not retried until the file changes.
 * 
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "FsImageUrlResult".
 */
export interface FsImageUrlResult {
state: ("ready" | "pending" | "failed")
/**
 * Present when state is ready.
 */
url?: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "FsListResult".
 */
export interface FsListResult {
entries: FsEntry[]
}
/**
 * For sidecars only: a view that calls fs.localPath gets -32000. Needs the fs.direct permission. The path is on the sidecar's own device; a URI that names another device gets -32004 (ADR-64).
 * 
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "FsLocalPathResult".
 */
export interface FsLocalPathResult {
/**
 * An OS path on the sidecar's own device.
 */
path: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "FsReadParams".
 */
export interface FsReadParams {
encoding?: Encoding
/**
 * Bytes to read; to the end when left out.
 */
length?: number
/**
 * First byte to read.
 */
offset?: number
uri: Uri
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "FsReadResult".
 */
export interface FsReadResult {
content: string
encoding: Encoding
/**
 * Size of the whole file in bytes.
 */
size?: number
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "FsRenameParams".
 */
export interface FsRenameParams {
from: Uri
overwrite?: boolean
to: Uri
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "FsRescanParams".
 */
export interface FsRescanParams {
root: Uri
watchId: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "FsStat".
 */
export interface FsStat {
kind: FsEntryKind
/**
 * Last change, in milliseconds since the Unix epoch.
 */
modifiedMs?: number
readonly?: boolean
size: number
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "FsStreamUrlResult".
 */
export interface FsStreamUrlResult {
/**
 * A URL on the sprout's own origin (sprout://<id>/.croft/stream/<token>) for a media element; supports Range requests. The token is unguessable, tied to the sprout and to this one file, and expires.
 */
url: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "FsUnwatchParams".
 */
export interface FsUnwatchParams {
watchId: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "FsUriParams".
 */
export interface FsUriParams {
uri: Uri
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "FsWatchParams".
 */
export interface FsWatchParams {
recursive?: boolean
uri: Uri
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "FsWatchResult".
 */
export interface FsWatchResult {
watchId: string
}
/**
 * Writes are atomic: the host writes a temporary file and renames it.
 * 
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "FsWriteParams".
 */
export interface FsWriteParams {
content: string
createParents?: boolean
encoding?: Encoding
uri: Uri
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "HttpCancelParams".
 */
export interface HttpCancelParams {
id: Id
}
/**
 * Header names to values; a repeated header is joined with a comma.
 * 
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "HttpHeaders".
 */
export interface HttpHeaders {
[k: string]: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "HttpRequestParams".
 */
export interface HttpRequestParams {
body?: Bytes
followRedirects?: boolean
headers?: HttpHeaders
method: string
timeoutMs?: number
url: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "HttpResponse".
 */
export interface HttpResponse {
body: Bytes
elapsedMs?: number
headers: HttpHeaders
status: number
statusText?: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "IntegrationsAvailableParams".
 */
export interface IntegrationsAvailableParams {
interface: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "IntegrationsAvailableResult".
 */
export interface IntegrationsAvailableResult {
available: boolean
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "IntegrationsChangedParams".
 */
export interface IntegrationsChangedParams {
available: boolean
interface: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "JobsFinishParams".
 */
export interface JobsFinishParams {
/**
 * Why the job failed; left out on success.
 */
error?: string
token: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "JobsStartParams".
 */
export interface JobsStartParams {
cancellable?: boolean
title: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "JobsStartResult".
 */
export interface JobsStartResult {
token: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "JobsTokenParams".
 */
export interface JobsTokenParams {
token: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "JobsUpdateParams".
 */
export interface JobsUpdateParams {
fraction?: number
message?: string
token: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "LifecycleRestoreStateParams".
 */
export interface LifecycleRestoreStateParams {
state: Json
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "LifecycleSaveStateResult".
 */
export interface LifecycleSaveStateResult {
state: Json
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "McpCallParams".
 */
export interface McpCallParams {
input: Json
tool: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "McpCallResult".
 */
export interface McpCallResult {
isError?: boolean
output: Json
}
/**
 * The host asks the sprout chosen as opener to show these resources. It activates and focuses the sprout, applies the layout, holds the request until the sprout's initialized, and sends it to the view the opener names (ADR-67).
 * 
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "OpenersHandleParams".
 */
export interface OpenersHandleParams {
/**
 * The workbench layout to apply first (ADR-68).
 */
layoutId?: string
/**
 * The id of the opener the manifest declares.
 */
openerId: string
reason: ("open" | "systemAction" | "drop")
/**
 * @minItems 1
 */
uris: [Uri, ...(Uri)[]]
/**
 * The view that receives it, from the opener's view key.
 */
viewId?: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "OpenersHandleResult".
 */
export interface OpenersHandleResult {
/**
 * false makes the host try the next opener and show a notice.
 */
handled: boolean
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "OpenersOpenParams".
 */
export interface OpenersOpenParams {
preferSprout?: SproutId
/**
 * sprout (the default): the sprout that is the opener. system: the OS's default app; needs the system.open permission, and executable and script types always ask again. ask: the host's Open With picker.
 */
target?: ("sprout" | "system" | "ask")
uri: Uri
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "OpenersOpenResult".
 */
export interface OpenersOpenResult {
opened: boolean
sproutId?: SproutId
}
/**
 * Closes the program's input, so one that reads until the end of its input can finish by itself. Safe to repeat; process.write afterwards fails.
 * 
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "ProcessCloseStdinParams".
 */
export interface ProcessCloseStdinParams {
processId: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "ProcessExitParams".
 */
export interface ProcessExitParams {
/**
 * Exit code; absent when a signal ended the process.
 */
code?: number
processId: string
signal?: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "ProcessKillParams".
 */
export interface ProcessKillParams {
processId: string
signal?: ("term" | "kill" | "int")
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "ProcessOutputParams".
 */
export interface ProcessOutputParams {
data: string
encoding: Encoding
processId: string
stream: ("stdout" | "stderr")
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "ProcessSpawnParams".
 */
export interface ProcessSpawnParams {
args?: string[]
/**
 * An executable name, resolved by the host. With the manifest permission `process = ["storage"]` it may instead be a relative path under the sprout's storage root, such as bin/ffmpeg: never absolute, never with `..`, and not through a link that leaves storage.
 */
command: string
cwd?: Uri
/**
 * An absolute folder on this device, outside the open project. Never together with `cwd`. The user is asked once per folder (Allow once, for this session, or always); a sprout that never gets a yes can't run there.
 */
cwdPath?: string
env?: {
[k: string]: string
}
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "ProcessSpawnResult".
 */
export interface ProcessSpawnResult {
processId: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "ProcessWriteParams".
 */
export interface ProcessWriteParams {
data: string
encoding: Encoding
processId: string
}
/**
 * An open project. The host owns projects; sprouts read them.
 * 
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "Project".
 */
export interface Project {
id: ProjectId
/**
 * Kinds detected or added, for example rust or git.
 */
kinds?: string[]
name: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "ProjectsActiveResult".
 */
export interface ProjectsActiveResult {
/**
 * null when no project is open.
 */
project: (Project | null)
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "ProjectsAddKindParams".
 */
export interface ProjectsAddKindParams {
kind: string
projectId: ProjectId
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "ProjectsListResult".
 */
export interface ProjectsListResult {
projects: Project[]
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "ProjectsRootsParams".
 */
export interface ProjectsRootsParams {
projectId: ProjectId
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "ProjectsRootsResult".
 */
export interface ProjectsRootsResult {
roots: Uri[]
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "ProjectsSelectionResult".
 */
export interface ProjectsSelectionResult {
selection: Selection
}
/**
 * What is selected in the shared file tree.
 * 
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "Selection".
 */
export interface Selection {
projectId?: ProjectId
uris: Uri[]
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "ProjectsSetSelectionParams".
 */
export interface ProjectsSetSelectionParams {
selection: Selection
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "ProtocolCancelParams".
 */
export interface ProtocolCancelParams {
id: Id
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "ProtocolInitializeParams".
 */
export interface ProtocolInitializeParams {
/**
 * The plugin API version the host serves (SemVer).
 */
apiVersion: string
device: {
id: DeviceId
}
field: {
id: FieldId
}
/**
 * BCP 47, for example en or id-ID.
 */
locale: string
sprout: {
id: SproutId
version: string
}
/**
 * The field's theme tokens: --camo-* names to values.
 */
theme: {
[k: string]: string
}
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "ProtocolInitializeResult".
 */
export interface ProtocolInitializeResult {
/**
 * What the sprout offers, for example which optional methods it serves.
 */
capabilities?: {

}
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "ProtocolProgressParams".
 */
export interface ProtocolProgressParams {
token: Id
value: Json
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "ProvidersAvailableParams".
 */
export interface ProvidersAvailableParams {
interface: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "ProvidersAvailableResult".
 */
export interface ProvidersAvailableResult {
available: boolean
/**
 * The provided interface version, when available.
 */
version?: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "ProvidersCallParams".
 */
export interface ProvidersCallParams {
/**
 * For example scm or archive.
 */
interface: string
method: string
params?: Json
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "SecretsGetResult".
 */
export interface SecretsGetResult {
/**
 * null when there is no such secret.
 */
value: (string | null)
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "SecretsNameParams".
 */
export interface SecretsNameParams {
name: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "SecretsSetParams".
 */
export interface SecretsSetParams {
name: string
value: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "SettingsChangedParams".
 */
export interface SettingsChangedParams {
key: string
value: Json
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "SettingsGetParams".
 */
export interface SettingsGetParams {
key: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "SettingsGetResult".
 */
export interface SettingsGetResult {
value: Json
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "SidecarCallParams".
 */
export interface SidecarCallParams {
/**
 * The sidecar method, a name the sprout chooses.
 */
method: string
params?: Json
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "StoragePathResult".
 */
export interface StoragePathResult {
path: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "StorageUsageResult".
 */
export interface StorageUsageResult {
cacheBytes: number
dataBytes: number
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "StreamsIdParams".
 */
export interface StreamsIdParams {
streamId: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "StreamsOpenParams".
 */
export interface StreamsOpenParams {
/**
 * What the stream carries, for example thumbnail or video.
 */
kind: string
/**
 * With uri: the first byte to read. To seek, close the stream and open another at the new offset.
 */
offset?: number
/**
 * A resource address: croft://<device>/<project>/<path>, with the local device implied (ADR-58). Views never see OS paths.
 */
uri?: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "StreamsOpenResult".
 */
export interface StreamsOpenResult {
streamId: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "StreamsReadParams".
 */
export interface StreamsReadParams {
/**
 * At most this many bytes; 65536 when left out, and never more than 1 MiB.
 */
maxBytes?: number
streamId: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "StreamsReadResult".
 */
export interface StreamsReadResult {
/**
 * The next bytes, base64. Empty only when done, or when the wait ran out with the stream still open.
 */
data: string
/**
 * The stream is closed (or the file ended) and nothing is left to read.
 */
done: boolean
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "StreamsWriteParams".
 */
export interface StreamsWriteParams {
/**
 * A chunk, base64.
 */
data: string
streamId: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "SwitchersItem".
 */
export interface SwitchersItem {
description?: string
id: string
label: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "SwitchersSetCurrentParams".
 */
export interface SwitchersSetCurrentParams {
itemId: string
switcherId: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "SwitchersSetItemsParams".
 */
export interface SwitchersSetItemsParams {
items: SwitchersItem[]
switcherId: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "TerminalDataParams".
 */
export interface TerminalDataParams {
data: string
terminalId: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "TerminalExitParams".
 */
export interface TerminalExitParams {
code?: number
terminalId: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "TerminalIdParams".
 */
export interface TerminalIdParams {
terminalId: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "TerminalOpenParams".
 */
export interface TerminalOpenParams {
cwd: Uri
name?: string
shell?: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "TerminalOpenResult".
 */
export interface TerminalOpenResult {
terminalId: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "TerminalResizeParams".
 */
export interface TerminalResizeParams {
cols: number
rows: number
terminalId: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "TerminalWriteParams".
 */
export interface TerminalWriteParams {
data: string
terminalId: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "ToolsEnsureParams".
 */
export interface ToolsEnsureParams {
toolId: string
version: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "ToolsEnsureResult".
 */
export interface ToolsEnsureResult {
path: string
}
/**
 * The badge on the sprout's dock icon; both fields left out clears it.
 * 
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "UiBadgeParams".
 */
export interface UiBadgeParams {
count?: number
dot?: boolean
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "UiConfirmParams".
 */
export interface UiConfirmParams {
confirmLabel?: string
destructive?: boolean
message: string
title?: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "UiConfirmResult".
 */
export interface UiConfirmResult {
confirmed: boolean
}
/**
 * The host tells the view that full screen began or ended, including when the user left it with Esc.
 * 
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "UiFullScreenChangedParams".
 */
export interface UiFullScreenChangedParams {
on: boolean
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "UiInputParams".
 */
export interface UiInputParams {
password?: boolean
placeholder?: string
prompt: string
value?: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "UiInputResult".
 */
export interface UiInputResult {
/**
 * null when the user cancelled.
 */
value: (string | null)
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "UiNotifyParams".
 */
export interface UiNotifyParams {
level: ("info" | "success" | "warning" | "error")
message: string
title?: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "UiPickItem".
 */
export interface UiPickItem {
description?: string
id: string
label: string
}
/**
 * Creates or updates the progress item with this id; done removes it. For work that belongs in the status bar's job list, use jobs.
 * 
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "UiProgressParams".
 */
export interface UiProgressParams {
done?: boolean
/**
 * 0 to 1; left out when the length is unknown.
 */
fraction?: number
id: string
message?: string
title: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "UiQuickPickParams".
 */
export interface UiQuickPickParams {
items: UiPickItem[]
multiple?: boolean
placeholder?: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "UiQuickPickResult".
 */
export interface UiQuickPickResult {
/**
 * The chosen item ids; null when the user dismissed it.
 */
ids: (string[] | null)
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "UiResourceMenuItem".
 */
export interface UiResourceMenuItem {
disabled?: boolean
id: string
label: string
}
/**
 * Opens the host's resource menu at a point: the sprout's own items, then one standard section the same in every sprout (Reveal, Open With, Copy Path), which runs in the host. A click in host-drawn UI is the user's consent, so the standard items need no extra permission (ADR-67).
 * 
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "UiResourceMenuParams".
 */
export interface UiResourceMenuParams {
/**
 * Where to open the menu, in CSS pixels of the view.
 */
at: {
x: number
y: number
}
/**
 * The sprout's own items, shown above the standard section.
 */
items: UiResourceMenuItem[]
/**
 * @minItems 1
 */
uris: [Uri, ...(Uri)[]]
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "UiResourceMenuResult".
 */
export interface UiResourceMenuResult {
/**
 * The id of the sprout's own item the user chose; left out when the user chose a standard item or dismissed the menu.
 */
chosen?: string
}
/**
 * Asks the host to enter or leave full screen for this view. Only the focused, visible view may call it; otherwise -32000. The host decides what full screen means on each platform (the window on desktop, hiding the bottom bar on a phone) and draws the way out (Esc and an 'Esc to exit' hint). No permission is needed.
 * 
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "UiSetFullScreenParams".
 */
export interface UiSetFullScreenParams {
on: boolean
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "UiStatusItemParams".
 */
export interface UiStatusItemParams {
/**
 * A command id run when the item is clicked.
 */
command?: string
hidden?: boolean
id: string
text?: string
tooltip?: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "WorkbenchCurrentResult".
 */
export interface WorkbenchCurrentResult {
layoutId: string
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "WorkbenchLayoutChangedParams".
 */
export interface WorkbenchLayoutChangedParams {
layoutId: string
params?: Json
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "WorkbenchSetLayoutParams".
 */
export interface WorkbenchSetLayoutParams {
layoutId: string
params?: Json
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "WorkbenchSetSideParams".
 */
export interface WorkbenchSetSideParams {
open: boolean
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "WorkbenchSetSideResult".
 */
export interface WorkbenchSetSideResult {
open: boolean
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "WorkbenchSideChangedParams".
 */
export interface WorkbenchSideChangedParams {
open: boolean
/**
 * The width the side area has, or has when open, in CSS px.
 */
width: number
}
/**
 * This interface was referenced by `PluginApiV0`'s JSON-Schema
 * via the `definition` "WorkbenchSideResult".
 */
export interface WorkbenchSideResult {
open: boolean
/**
 * The width the side area has, or has when open, in CSS px.
 */
width: number
}

/** Whether a method expects an answer. */
export type MethodKind = "request" | "notification";

/** Who may send a method. */
export type MethodDirection = "sproutToHost" | "hostToSprout" | "both";

/** One method of the plugin API. */
export interface MethodInfo {
  readonly kind: MethodKind;
  readonly direction: MethodDirection;
  /** The params type's name in this module, when the method takes params. */
  readonly params?: string;
  /** The result type's name; absent for a notification. */
  readonly result?: string;
}

/** Every method of plugin API v0, by name. */
export const METHODS = {
  "$/cancelRequest": { kind: "notification", direction: "both", params: "ProtocolCancelParams" },
  "$/progress": { kind: "notification", direction: "both", params: "ProtocolProgressParams" },
  "clipboard.read": { kind: "request", direction: "sproutToHost", params: "ClipboardReadParams", result: "ClipboardReadResult" },
  "clipboard.write": { kind: "request", direction: "sproutToHost", params: "ClipboardWriteParams", result: "Null" },
  "commands.execute": { kind: "request", direction: "both", params: "CommandsExecuteParams", result: "Json" },
  "commands.register": { kind: "request", direction: "sproutToHost", params: "CommandsRegisterParams", result: "Null" },
  "companions.hide": { kind: "request", direction: "sproutToHost", params: "CompanionsViewParams", result: "Null" },
  "companions.show": { kind: "request", direction: "sproutToHost", params: "CompanionsViewParams", result: "Null" },
  "events.event": { kind: "notification", direction: "hostToSprout", params: "EventsEventParams" },
  "events.publish": { kind: "request", direction: "sproutToHost", params: "EventsEventParams", result: "Null" },
  "events.subscribe": { kind: "request", direction: "sproutToHost", params: "EventsTopicParams", result: "Null" },
  "events.unsubscribe": { kind: "request", direction: "sproutToHost", params: "EventsTopicParams", result: "Null" },
  "exit": { kind: "notification", direction: "hostToSprout" },
  "fs.changed": { kind: "notification", direction: "hostToSprout", params: "FsChangedParams" },
  "fs.delete": { kind: "request", direction: "sproutToHost", params: "FsUriParams", result: "Null" },
  "fs.imageReady": { kind: "notification", direction: "hostToSprout", params: "FsImageReadyParams" },
  "fs.imageUrl": { kind: "request", direction: "sproutToHost", params: "FsImageUrlParams", result: "FsImageUrlResult" },
  "fs.list": { kind: "request", direction: "sproutToHost", params: "FsUriParams", result: "FsListResult" },
  "fs.localPath": { kind: "request", direction: "sproutToHost", params: "FsUriParams", result: "FsLocalPathResult" },
  "fs.read": { kind: "request", direction: "sproutToHost", params: "FsReadParams", result: "FsReadResult" },
  "fs.rename": { kind: "request", direction: "sproutToHost", params: "FsRenameParams", result: "Null" },
  "fs.rescan": { kind: "notification", direction: "hostToSprout", params: "FsRescanParams" },
  "fs.reveal": { kind: "request", direction: "sproutToHost", params: "FsUriParams", result: "Null" },
  "fs.stat": { kind: "request", direction: "sproutToHost", params: "FsUriParams", result: "FsStat" },
  "fs.streamUrl": { kind: "request", direction: "sproutToHost", params: "FsUriParams", result: "FsStreamUrlResult" },
  "fs.unwatch": { kind: "request", direction: "sproutToHost", params: "FsUnwatchParams", result: "Null" },
  "fs.watch": { kind: "request", direction: "sproutToHost", params: "FsWatchParams", result: "FsWatchResult" },
  "fs.write": { kind: "request", direction: "sproutToHost", params: "FsWriteParams", result: "Null" },
  "http.cancel": { kind: "request", direction: "sproutToHost", params: "HttpCancelParams", result: "Null" },
  "http.request": { kind: "request", direction: "sproutToHost", params: "HttpRequestParams", result: "HttpResponse" },
  "initialize": { kind: "request", direction: "hostToSprout", params: "ProtocolInitializeParams", result: "ProtocolInitializeResult" },
  "initialized": { kind: "notification", direction: "hostToSprout" },
  "integrations.available": { kind: "request", direction: "sproutToHost", params: "IntegrationsAvailableParams", result: "IntegrationsAvailableResult" },
  "integrations.changed": { kind: "notification", direction: "hostToSprout", params: "IntegrationsChangedParams" },
  "jobs.cancel": { kind: "notification", direction: "hostToSprout", params: "JobsTokenParams" },
  "jobs.finish": { kind: "request", direction: "sproutToHost", params: "JobsFinishParams", result: "Null" },
  "jobs.start": { kind: "request", direction: "sproutToHost", params: "JobsStartParams", result: "JobsStartResult" },
  "jobs.update": { kind: "request", direction: "sproutToHost", params: "JobsUpdateParams", result: "Null" },
  "lifecycle.hidden": { kind: "notification", direction: "hostToSprout" },
  "lifecycle.restoreState": { kind: "request", direction: "hostToSprout", params: "LifecycleRestoreStateParams", result: "Null" },
  "lifecycle.saveState": { kind: "request", direction: "hostToSprout", result: "LifecycleSaveStateResult" },
  "lifecycle.shown": { kind: "notification", direction: "hostToSprout" },
  "mcp.call": { kind: "request", direction: "hostToSprout", params: "McpCallParams", result: "McpCallResult" },
  "openers.handle": { kind: "request", direction: "hostToSprout", params: "OpenersHandleParams", result: "OpenersHandleResult" },
  "openers.open": { kind: "request", direction: "sproutToHost", params: "OpenersOpenParams", result: "OpenersOpenResult" },
  "process.closeStdin": { kind: "request", direction: "sproutToHost", params: "ProcessCloseStdinParams", result: "Null" },
  "process.exit": { kind: "notification", direction: "hostToSprout", params: "ProcessExitParams" },
  "process.kill": { kind: "request", direction: "sproutToHost", params: "ProcessKillParams", result: "Null" },
  "process.output": { kind: "notification", direction: "hostToSprout", params: "ProcessOutputParams" },
  "process.spawn": { kind: "request", direction: "sproutToHost", params: "ProcessSpawnParams", result: "ProcessSpawnResult" },
  "process.write": { kind: "request", direction: "sproutToHost", params: "ProcessWriteParams", result: "Null" },
  "projects.active": { kind: "request", direction: "sproutToHost", result: "ProjectsActiveResult" },
  "projects.addKind": { kind: "request", direction: "sproutToHost", params: "ProjectsAddKindParams", result: "Null" },
  "projects.list": { kind: "request", direction: "sproutToHost", result: "ProjectsListResult" },
  "projects.roots": { kind: "request", direction: "sproutToHost", params: "ProjectsRootsParams", result: "ProjectsRootsResult" },
  "projects.selection": { kind: "request", direction: "sproutToHost", result: "ProjectsSelectionResult" },
  "projects.setSelection": { kind: "request", direction: "sproutToHost", params: "ProjectsSetSelectionParams", result: "Null" },
  "providers.available": { kind: "request", direction: "sproutToHost", params: "ProvidersAvailableParams", result: "ProvidersAvailableResult" },
  "providers.call": { kind: "request", direction: "sproutToHost", params: "ProvidersCallParams", result: "Json" },
  "secrets.delete": { kind: "request", direction: "sproutToHost", params: "SecretsNameParams", result: "Null" },
  "secrets.get": { kind: "request", direction: "sproutToHost", params: "SecretsNameParams", result: "SecretsGetResult" },
  "secrets.set": { kind: "request", direction: "sproutToHost", params: "SecretsSetParams", result: "Null" },
  "settings.changed": { kind: "notification", direction: "hostToSprout", params: "SettingsChangedParams" },
  "settings.get": { kind: "request", direction: "sproutToHost", params: "SettingsGetParams", result: "SettingsGetResult" },
  "shutdown": { kind: "request", direction: "hostToSprout", result: "Null" },
  "sidecar.call": { kind: "request", direction: "sproutToHost", params: "SidecarCallParams", result: "Json" },
  "storage.cachePath": { kind: "request", direction: "sproutToHost", result: "StoragePathResult" },
  "storage.path": { kind: "request", direction: "sproutToHost", result: "StoragePathResult" },
  "storage.usage": { kind: "request", direction: "sproutToHost", result: "StorageUsageResult" },
  "streams.close": { kind: "request", direction: "sproutToHost", params: "StreamsIdParams", result: "Null" },
  "streams.open": { kind: "request", direction: "sproutToHost", params: "StreamsOpenParams", result: "StreamsOpenResult" },
  "streams.read": { kind: "request", direction: "sproutToHost", params: "StreamsReadParams", result: "StreamsReadResult" },
  "streams.write": { kind: "request", direction: "sproutToHost", params: "StreamsWriteParams", result: "Null" },
  "switchers.selected": { kind: "notification", direction: "hostToSprout", params: "SwitchersSetCurrentParams" },
  "switchers.setCurrent": { kind: "request", direction: "sproutToHost", params: "SwitchersSetCurrentParams", result: "Null" },
  "switchers.setItems": { kind: "request", direction: "sproutToHost", params: "SwitchersSetItemsParams", result: "Null" },
  "terminal.close": { kind: "request", direction: "sproutToHost", params: "TerminalIdParams", result: "Null" },
  "terminal.data": { kind: "notification", direction: "hostToSprout", params: "TerminalDataParams" },
  "terminal.exit": { kind: "notification", direction: "hostToSprout", params: "TerminalExitParams" },
  "terminal.open": { kind: "request", direction: "sproutToHost", params: "TerminalOpenParams", result: "TerminalOpenResult" },
  "terminal.resize": { kind: "request", direction: "sproutToHost", params: "TerminalResizeParams", result: "Null" },
  "terminal.write": { kind: "request", direction: "sproutToHost", params: "TerminalWriteParams", result: "Null" },
  "tools.ensure": { kind: "request", direction: "sproutToHost", params: "ToolsEnsureParams", result: "ToolsEnsureResult" },
  "ui.badge": { kind: "request", direction: "sproutToHost", params: "UiBadgeParams", result: "Null" },
  "ui.confirm": { kind: "request", direction: "sproutToHost", params: "UiConfirmParams", result: "UiConfirmResult" },
  "ui.fullScreenChanged": { kind: "notification", direction: "hostToSprout", params: "UiFullScreenChangedParams" },
  "ui.input": { kind: "request", direction: "sproutToHost", params: "UiInputParams", result: "UiInputResult" },
  "ui.notify": { kind: "request", direction: "sproutToHost", params: "UiNotifyParams", result: "Null" },
  "ui.progress": { kind: "request", direction: "sproutToHost", params: "UiProgressParams", result: "Null" },
  "ui.quickPick": { kind: "request", direction: "sproutToHost", params: "UiQuickPickParams", result: "UiQuickPickResult" },
  "ui.resourceMenu": { kind: "request", direction: "sproutToHost", params: "UiResourceMenuParams", result: "UiResourceMenuResult" },
  "ui.setFullScreen": { kind: "request", direction: "sproutToHost", params: "UiSetFullScreenParams", result: "Null" },
  "ui.statusItem": { kind: "request", direction: "sproutToHost", params: "UiStatusItemParams", result: "Null" },
  "workbench.current": { kind: "request", direction: "sproutToHost", result: "WorkbenchCurrentResult" },
  "workbench.layoutChanged": { kind: "notification", direction: "hostToSprout", params: "WorkbenchLayoutChangedParams" },
  "workbench.setLayout": { kind: "request", direction: "sproutToHost", params: "WorkbenchSetLayoutParams", result: "Null" },
  "workbench.setSide": { kind: "request", direction: "sproutToHost", params: "WorkbenchSetSideParams", result: "WorkbenchSetSideResult" },
  "workbench.side": { kind: "request", direction: "sproutToHost", result: "WorkbenchSideResult" },
  "workbench.sideChanged": { kind: "notification", direction: "hostToSprout", params: "WorkbenchSideChangedParams" },
} as const satisfies Record<string, MethodInfo>;

/** The name of any method of the plugin API. */
export type MethodName = keyof typeof METHODS;

/** Each method's params and result types, for typed clients and servers. */
export interface MethodTypes {
  "$/cancelRequest": { params: ProtocolCancelParams; result: undefined };
  "$/progress": { params: ProtocolProgressParams; result: undefined };
  "clipboard.read": { params: ClipboardReadParams; result: ClipboardReadResult };
  "clipboard.write": { params: ClipboardWriteParams; result: Null };
  "commands.execute": { params: CommandsExecuteParams; result: Json };
  "commands.register": { params: CommandsRegisterParams; result: Null };
  "companions.hide": { params: CompanionsViewParams; result: Null };
  "companions.show": { params: CompanionsViewParams; result: Null };
  "events.event": { params: EventsEventParams; result: undefined };
  "events.publish": { params: EventsEventParams; result: Null };
  "events.subscribe": { params: EventsTopicParams; result: Null };
  "events.unsubscribe": { params: EventsTopicParams; result: Null };
  "exit": { params: undefined; result: undefined };
  "fs.changed": { params: FsChangedParams; result: undefined };
  "fs.delete": { params: FsUriParams; result: Null };
  "fs.imageReady": { params: FsImageReadyParams; result: undefined };
  "fs.imageUrl": { params: FsImageUrlParams; result: FsImageUrlResult };
  "fs.list": { params: FsUriParams; result: FsListResult };
  "fs.localPath": { params: FsUriParams; result: FsLocalPathResult };
  "fs.read": { params: FsReadParams; result: FsReadResult };
  "fs.rename": { params: FsRenameParams; result: Null };
  "fs.rescan": { params: FsRescanParams; result: undefined };
  "fs.reveal": { params: FsUriParams; result: Null };
  "fs.stat": { params: FsUriParams; result: FsStat };
  "fs.streamUrl": { params: FsUriParams; result: FsStreamUrlResult };
  "fs.unwatch": { params: FsUnwatchParams; result: Null };
  "fs.watch": { params: FsWatchParams; result: FsWatchResult };
  "fs.write": { params: FsWriteParams; result: Null };
  "http.cancel": { params: HttpCancelParams; result: Null };
  "http.request": { params: HttpRequestParams; result: HttpResponse };
  "initialize": { params: ProtocolInitializeParams; result: ProtocolInitializeResult };
  "initialized": { params: undefined; result: undefined };
  "integrations.available": { params: IntegrationsAvailableParams; result: IntegrationsAvailableResult };
  "integrations.changed": { params: IntegrationsChangedParams; result: undefined };
  "jobs.cancel": { params: JobsTokenParams; result: undefined };
  "jobs.finish": { params: JobsFinishParams; result: Null };
  "jobs.start": { params: JobsStartParams; result: JobsStartResult };
  "jobs.update": { params: JobsUpdateParams; result: Null };
  "lifecycle.hidden": { params: undefined; result: undefined };
  "lifecycle.restoreState": { params: LifecycleRestoreStateParams; result: Null };
  "lifecycle.saveState": { params: undefined; result: LifecycleSaveStateResult };
  "lifecycle.shown": { params: undefined; result: undefined };
  "mcp.call": { params: McpCallParams; result: McpCallResult };
  "openers.handle": { params: OpenersHandleParams; result: OpenersHandleResult };
  "openers.open": { params: OpenersOpenParams; result: OpenersOpenResult };
  "process.closeStdin": { params: ProcessCloseStdinParams; result: Null };
  "process.exit": { params: ProcessExitParams; result: undefined };
  "process.kill": { params: ProcessKillParams; result: Null };
  "process.output": { params: ProcessOutputParams; result: undefined };
  "process.spawn": { params: ProcessSpawnParams; result: ProcessSpawnResult };
  "process.write": { params: ProcessWriteParams; result: Null };
  "projects.active": { params: undefined; result: ProjectsActiveResult };
  "projects.addKind": { params: ProjectsAddKindParams; result: Null };
  "projects.list": { params: undefined; result: ProjectsListResult };
  "projects.roots": { params: ProjectsRootsParams; result: ProjectsRootsResult };
  "projects.selection": { params: undefined; result: ProjectsSelectionResult };
  "projects.setSelection": { params: ProjectsSetSelectionParams; result: Null };
  "providers.available": { params: ProvidersAvailableParams; result: ProvidersAvailableResult };
  "providers.call": { params: ProvidersCallParams; result: Json };
  "secrets.delete": { params: SecretsNameParams; result: Null };
  "secrets.get": { params: SecretsNameParams; result: SecretsGetResult };
  "secrets.set": { params: SecretsSetParams; result: Null };
  "settings.changed": { params: SettingsChangedParams; result: undefined };
  "settings.get": { params: SettingsGetParams; result: SettingsGetResult };
  "shutdown": { params: undefined; result: Null };
  "sidecar.call": { params: SidecarCallParams; result: Json };
  "storage.cachePath": { params: undefined; result: StoragePathResult };
  "storage.path": { params: undefined; result: StoragePathResult };
  "storage.usage": { params: undefined; result: StorageUsageResult };
  "streams.close": { params: StreamsIdParams; result: Null };
  "streams.open": { params: StreamsOpenParams; result: StreamsOpenResult };
  "streams.read": { params: StreamsReadParams; result: StreamsReadResult };
  "streams.write": { params: StreamsWriteParams; result: Null };
  "switchers.selected": { params: SwitchersSetCurrentParams; result: undefined };
  "switchers.setCurrent": { params: SwitchersSetCurrentParams; result: Null };
  "switchers.setItems": { params: SwitchersSetItemsParams; result: Null };
  "terminal.close": { params: TerminalIdParams; result: Null };
  "terminal.data": { params: TerminalDataParams; result: undefined };
  "terminal.exit": { params: TerminalExitParams; result: undefined };
  "terminal.open": { params: TerminalOpenParams; result: TerminalOpenResult };
  "terminal.resize": { params: TerminalResizeParams; result: Null };
  "terminal.write": { params: TerminalWriteParams; result: Null };
  "tools.ensure": { params: ToolsEnsureParams; result: ToolsEnsureResult };
  "ui.badge": { params: UiBadgeParams; result: Null };
  "ui.confirm": { params: UiConfirmParams; result: UiConfirmResult };
  "ui.fullScreenChanged": { params: UiFullScreenChangedParams; result: undefined };
  "ui.input": { params: UiInputParams; result: UiInputResult };
  "ui.notify": { params: UiNotifyParams; result: Null };
  "ui.progress": { params: UiProgressParams; result: Null };
  "ui.quickPick": { params: UiQuickPickParams; result: UiQuickPickResult };
  "ui.resourceMenu": { params: UiResourceMenuParams; result: UiResourceMenuResult };
  "ui.setFullScreen": { params: UiSetFullScreenParams; result: Null };
  "ui.statusItem": { params: UiStatusItemParams; result: Null };
  "workbench.current": { params: undefined; result: WorkbenchCurrentResult };
  "workbench.layoutChanged": { params: WorkbenchLayoutChangedParams; result: undefined };
  "workbench.setLayout": { params: WorkbenchSetLayoutParams; result: Null };
  "workbench.setSide": { params: WorkbenchSetSideParams; result: WorkbenchSetSideResult };
  "workbench.side": { params: undefined; result: WorkbenchSideResult };
  "workbench.sideChanged": { params: WorkbenchSideChangedParams; result: undefined };
}

/** The host's own event topics and their payload types. */
export interface TopicPayloads {
  "field.switched": EventsFieldPayload;
  "fs.changed": EventsFsChangedPayload;
  "fs.rescan": EventsFsRescanPayload;
  "keymap.changed": EventsKeymapPayload;
  "project.activated": Project;
  "project.closed": Project;
  "project.opened": Project;
  "selection.changed": Selection;
  "sprout.focused": EventsSproutPayload;
  "sprout.hidden": EventsSproutPayload;
  "theme.changed": EventsThemePayload;
}
