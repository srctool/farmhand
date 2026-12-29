// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

/** Joins a view to Croft's plugin API: the sidecar calls and the sidecar's events (M4-1). */

/** What this file needs of Croft's view client; the SDK's `ViewClient` fits it. */
export interface Peer {
  request(method: string, params?: unknown): Promise<unknown>;
  onNotification(method: string, handler: (params: unknown) => void): unknown;
}

/**
 * The prefix of every topic the sidecar publishes (`srctool.farmhand.chat.event`, …): one constant. Croft's
 * real host refuses `events.publish` for a topic that does not start with the sprout id, so every
 * topic starts with `srctool.farmhand.` (decided by the user, M4); the sidecar spells the same names.
 */
export const TOPIC_PREFIX = "srctool.farmhand.";

/** The `Host` the controllers use: a call to the sprout's own sidecar (`sidecar.call`, no permission). */
export function hostFrom(peer: Peer): { call<T>(method: string, params?: unknown): Promise<T> } {
  return {
    call: <T>(method: string, params?: unknown) =>
      peer.request("sidecar.call", { method, params: params ?? {} }) as Promise<T>,
  };
}

/** The wire topic of a sidecar event name such as `chat.event`. */
export function topicOf(name: string): string {
  return `${TOPIC_PREFIX}${name}`;
}

/**
 * Listens to sidecar events: one `events.subscribe` per name, and `fn(name, payload)` for each
 * `events.event` that carries one of them. A subscribe the host refuses is not fatal: the view
 * then misses that event and still works from its own calls.
 */
export async function subscribe(
  peer: Peer,
  names: readonly string[],
  fn: (name: string, payload: unknown) => void,
): Promise<void> {
  const byTopic = new Map(names.map((n) => [topicOf(n), n]));
  peer.onNotification("events.event", (params) => {
    const p = params as { topic?: string; payload?: unknown } | null;
    const name = p?.topic === undefined ? undefined : byTopic.get(p.topic);
    if (name !== undefined) fn(name, p?.payload);
  });
  await Promise.all(
    [...byTopic.keys()].map((topic) =>
      peer.request("events.subscribe", { topic }).catch(() => null),
    ),
  );
}

/** The folder a Croft file URI names (`file:///a%20b/` → `/a b`), without a trailing slash. */
export function pathOfUri(uri: string): string {
  const path = uri.startsWith("file://") ? decodeURIComponent(new URL(uri).pathname) : uri;
  return path.length > 1 ? path.replace(/\/+$/, "") : path;
}

/**
 * The open project's folder as a path, or `null` when no project is open. Croft hands a view URIs;
 * the sidecar works with paths (it runs `claude` there), so the view converts once, here.
 */
export async function projectRoot(peer: Peer): Promise<string | null> {
  const { project } = (await peer.request("projects.active")) as { project: { id: string } | null };
  if (!project) return null;
  const { roots } = (await peer.request("projects.roots", { projectId: project.id })) as {
    roots: string[];
  };
  const first = roots[0];
  return first === undefined ? null : pathOfUri(first);
}

/** The projects open in this field, with the address of each: where a handoff can go (FR-29). */
export async function openProjects(
  peer: Peer,
): Promise<{ id: string; name: string; root: string }[]> {
  const { projects } = (await peer.request("projects.list")) as {
    projects: { id: string; name?: string }[];
  };
  const found = await Promise.all(
    projects.map(async (p) => {
      const { roots } = (await peer.request("projects.roots", { projectId: p.id })) as {
        roots: string[];
      };
      return roots[0] ? { id: p.id, name: p.name ?? p.id, root: roots[0] } : null;
    }),
  );
  return found.filter((p) => p !== null);
}

/** The open project's name, for labels: its folder reaches a view only as an address. */
export async function projectName(peer: Peer): Promise<string | null> {
  const { project } = (await peer.request("projects.active")) as {
    project: { name?: string } | null;
  };
  return project?.name ?? null;
}

/** Sets the host's theme tokens as CSS variables, so the view follows Croft's light and dark. */
export function applyTheme(
  style: { setProperty(name: string, value: string): void },
  tokens: Record<string, string> | undefined,
): void {
  for (const [name, value] of Object.entries(tokens ?? {})) style.setProperty(name, value);
}
