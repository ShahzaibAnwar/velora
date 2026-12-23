// Quality choices for video sites. The remembered quality is `best`, a height such as `1080`, `audio`
// or `mp3`; the engine applies the same rule to links sent straight from a browser.

import type { MediaVariant, ResolvedMedia } from "@/types/engine";

export const PLAYLIST_QUALITIES = [
  { value: "best", label: "Best available" },
  { value: "2160", label: "Up to 4K" },
  { value: "1080", label: "Up to 1080p" },
  { value: "720", label: "Up to 720p" },
  { value: "480", label: "Up to 480p" },
  { value: "audio", label: "Audio only" },
  { value: "mp3", label: "Audio only · MP3" },
];

/** What to ask yt-dlp for when a video's own formats aren't known yet (playlists). */
export function formatFor(quality: string): { mediaFormat: string; mediaAudio: string | null; ext: string } {
  if (quality === "mp3") return { mediaFormat: "ba/b", mediaAudio: "mp3", ext: "mp3" };
  if (quality === "audio") return { mediaFormat: "ba[ext=m4a]/ba/b", mediaAudio: null, ext: "m4a" };
  const h = Number(quality);
  if (!h) return { mediaFormat: "bv*+ba/b", mediaAudio: null, ext: "mp4" };
  // Up to 1080p an MP4 plays everywhere; above that sites mostly offer newer codecs only.
  const mp4 = h <= 1080 ? `bv*[height<=${h}][ext=mp4]+ba[ext=m4a]/` : "";
  return { mediaFormat: `${mp4}bv*[height<=${h}]+ba/b[height<=${h}]/bv*+ba/b`, mediaAudio: null, ext: "mp4" };
}

export function qualityOf(media: ResolvedMedia, index: number): string {
  const v = media.variants[index];
  if (v?.audioFormat) return v.audioFormat;
  if (v?.mime.startsWith("audio/")) return "audio";
  return index === 0 || !v?.height ? "best" : String(v.height);
}

/** Index of the variant that fits the remembered quality best. */
export function preferredVariant(media: ResolvedMedia, quality: string | undefined): number {
  const find = (f: (v: MediaVariant) => boolean) => media.variants.findIndex(f);
  if (quality === "mp3" || quality === "audio") return Math.max(0, find((v) => v.mime.startsWith("audio/") && Boolean(v.audioFormat) === (quality === "mp3")));
  const max = Number(quality);
  if (!max) return 0;
  const fits = find((v) => v.height != null && v.height <= max);
  if (fits >= 0) return fits;
  const smallest = media.variants.map((v) => v.height != null).lastIndexOf(true);
  return Math.max(0, smallest);
}

const base = (id: string) => id.replace(/^auto:/, "").split("-")[0];

export function preferredSubtitles(media: ResolvedMedia, language: string | undefined): string {
  return (language && media.subtitles.find((t) => base(t.id) === base(language))?.id) || "";
}

export function formatDuration(secs: number | null): string {
  if (secs == null) return "";
  const [h, m, s] = [Math.floor(secs / 3600), Math.floor((secs % 3600) / 60), Math.floor(secs % 60)];
  return h ? `${h}:${String(m).padStart(2, "0")}:${String(s).padStart(2, "0")}` : `${m}:${String(s).padStart(2, "0")}`;
}

/** A playlist title as a folder name. The engine validates the full path again. */
export function folderName(title: string): string {
  // eslint-disable-next-line no-control-regex
  const clean = title.replace(/[<>:"/\\|?*\u0000-\u001f]/g, "_").trim().slice(0, 100).replace(/[. ]+$/, "");
  return clean || "Playlist";
}
