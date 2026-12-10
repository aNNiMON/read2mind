export type ItemKind = "article" | "note" | "mindmap" | "task" | "video";
export type ItemStatus =
  | "new"
  | "planned_high"
  | "planned"
  | "planned_low"
  | "in_progress"
  | "paused"
  | "done"
  | "rejected";

export interface Item {
  path: string;
  assetPath?: string;
  url?: string;
  title?: string;
  author?: string;
  name: string;
  assets: string[];
  attachmentsMetadata: Record<string, AttachmentMetadata>;
  tags: string[];
  created_at: string;
  kind?: ItemKind;
  status?: ItemStatus;
}

export type ItemResp =
  | { ok: true; items: Item[]; total: number }
  | { ok: false; error: string };

export type GetItemResp =
  | { ok: true; item: Item }
  | { ok: false; status?: number; error: string };

export type CreateResp =
  | { ok: true; item?: Item }
  | { ok: false; error: string };

export interface CreateItemPayload {
  kind: ItemKind;
  title?: string;
  url?: string;
  tags?: string;
  content?: string;
  created_at?: string;
}

export type AssetResp =
  | { ok: true; body: string; contentType: string }
  | { ok: false; status?: number; error: string };

export interface AttachmentMetadata {
  name: string;
  size: number;
}

export type Attachment = {
  path: string;
  content: boolean;
  note: boolean;
  attachments: string[];
  metadata: AttachmentMetadata[];
};

export type AttachmentsResp =
  | { ok: true; path: string; attachments: string[]; metadata: AttachmentMetadata[] }
  | { ok: false; error: string };

export type UploadResp = { ok: true } | { ok: false; error: string };

export type UpdateTagsResp = { ok: true } | { ok: false; error: string };

/** All known tags with their usage counts, from `GET /api/tags`. */
export type TagsResp =
  | { ok: true; tags: Record<string, number> }
  | { ok: false; error: string };

export type TagFreq = { name: string; count: number };

export interface SavedSearch {
  name: string;
  search?: string;
  kind?: ItemKind;
  status?: ItemStatus;
}

export type SavedSearchResp =
  | { ok: true; savedSearches: SavedSearch[] }
  | { ok: false; error: string };

export type UpdateStatusResp = { ok: true } | { ok: false; error: string };

export interface UpdateItemPayload {
  title: string;
  created_at: string;
  author?: string;
}

export type UpdateItemResp =
  | { ok: true; item?: Item }
  | { ok: false; error: string };

export type DeleteItemResp = { ok: true } | { ok: false; error: string };

export type DeleteAttachmentResp = { ok: true } | { ok: false; error: string };

/** AI-generatable content features, driving `POST /api/items/{item_path}/ai`. */
export type AiFeature = "summary" | "mindmap";

export type AiJobStatus = "in_progress" | "completed" | "skipped" | string;

export type GenerateAiResp = { ok: true; job: AiJob } | { ok: false; error: string };

export interface AiJob {
  id: string;
  status: AiJobStatus;
  filename: string;
}

export type AiJobResp = { ok: true; job: AiJob } | {
  ok: false;
  status?: number;
  error: string;
};

export type ResourceKind = "image" | "file";

export interface ExternalResource {
  url: string;
  kind: ResourceKind;
  suggested_filename: string;
}

export type ExternalResourcesResp =
  | { ok: true; resources: ExternalResource[] }
  | { ok: false; error: string };

export type DownloadResourcesJobStatus = "in_progress" | "completed" | "failed" | string;

export interface DownloadedResource {
  url: string;
  filename: string;
  size: number;
}

export interface DownloadResourceError {
  url: string;
  error: string;
}

export interface DownloadResourcesJob {
  id: string;
  status: DownloadResourcesJobStatus;
  total: number;
  completed: number;
  failed: number;
  downloaded: DownloadedResource[];
  errors: DownloadResourceError[];
}

export type DownloadResourcesJobResp =
  | { ok: true; job: DownloadResourcesJob }
  | { ok: false; status?: number; error: string };

/** Query filters */
export interface ItemQuery {
  tags?: string[];
  exclude?: string[];
  kind?: ItemKind;
  status?: ItemStatus;
  keyword?: string;
  author?: string;
  /** Date filter in `YYYY-MM-DD` format */
  after?: string;
  before?: string;
  /** Max number of items to return. */
  limit?: number;
  /** Number of items to skip, for pagination. */
  offset?: number;
}
