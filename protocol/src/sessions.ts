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
}

/** What a view needs from the host: calls to the sidecar. The SDK's client implements it. */
export interface Host {
  call<T>(method: string, params?: unknown): Promise<T>;
}
