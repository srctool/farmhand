// SPDX-License-Identifier: MPL-2.0
// Copyright (C) 2026 Farmhand contributors

/** Methods of docs/design/03 - Protocol.md › Profiles and Sessions, as the views call them. */

export type ChatState = "running" | "waiting" | "idle";

export interface Profile {
  id: string;
  name: string;
  icon: string;
  folder: string | null;
  signedIn: boolean | null;
  account: string | null;
  /** A Mac notification when a chat of this profile waits for you (FR-35); set with `profiles.update`. */
  notify: boolean;
  /** Its waiting chats count in the dock badge (FR-35). */
  badge: boolean;
}

export interface ProfilesList {
  profiles: Profile[];
  current: string;
}

export interface SessionSummary {
  id: string;
  title: string;
  pinned: boolean;
  /** ISO time of the last message. */
  lastActivity: string | null;
  state: ChatState;
  /** Set for a child session: the id of the session that started it (M1-14). */
  parentId?: string;
}

export interface SessionsListParams {
  root: string;
  profileId: string;
  query?: string;
  cursor?: string;
}

export interface SessionsList {
  sessions: SessionSummary[];
  cursor: string | null;
  /** With a `query`: true when older chats were checked by title only (the text budget ran out). */
  partial?: boolean;
}

/** `farmhand.sessions.archived` row (FR-36): an archived session of any profile. */
export interface ArchivedSession {
  id: string;
  /** `null` when no profiles are set up yet (the default one). */
  profileId: string | null;
  profileName: string;
  title: string;
  folder: string;
  lastActivity: string | null;
  /** `desktop` rows are read from Claude desktop and can only be brought back there. */
  source: "farmhand" | "desktop";
}

export interface ArchivedList {
  sessions: ArchivedSession[];
}

/** What a view needs from the host: calls to the sidecar. The SDK's client implements it. */
export interface Host {
  call<T>(method: string, params?: unknown): Promise<T>;
}
