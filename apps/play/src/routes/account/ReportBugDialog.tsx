import {
  useEffect,
  useRef,
  useState,
  type ChangeEvent,
  type ClipboardEvent,
  type DragEvent,
  type ReactElement,
  type RefObject,
} from "react";
import { ImagePlus, LoaderCircle, X } from "@spellwake/ui/icons";
import { Dialog, toast } from "@spellwake/ui";
import { useAccount } from "../../auth/AccountProvider";
import { ownerBearer } from "../../data/account";
import {
  collectBugDiagnostics,
  type BugAttachment,
  type BugDiagnosticsSnapshot,
} from "../../lib/bug-diagnostics";
import { friendlyErrorMessage, friendlyFailMessage } from "../../lib/friendly-errors";
import * as s from "./report-bug.css";

export const BUG_CATEGORIES = [
  { id: "visual", label: "Visual" },
  { id: "gameplay", label: "Gameplay" },
  { id: "cards", label: "Cards" },
  { id: "market", label: "Market" },
  { id: "other", label: "Other" },
] as const;

export type BugCategory = (typeof BUG_CATEGORIES)[number]["id"];

const MAX_ATTACHMENTS = 8;
const MAX_IMAGE_DIM = 1440;

async function fileToAttachment(file: File): Promise<BugAttachment | null> {
  if (!file.type.startsWith("image/")) return null;
  const objectUrl = URL.createObjectURL(file);
  try {
    const img = await new Promise<HTMLImageElement | null>((resolve) => {
      const el = new Image();
      el.onload = () => resolve(el);
      el.onerror = () => resolve(null);
      el.src = objectUrl;
    });
    if (!img || img.naturalWidth < 1 || img.naturalHeight < 1) return null;
    const scale = Math.min(
      1,
      MAX_IMAGE_DIM / Math.max(img.naturalWidth, img.naturalHeight),
    );
    const w = Math.max(1, Math.round(img.naturalWidth * scale));
    const h = Math.max(1, Math.round(img.naturalHeight * scale));
    const canvas = document.createElement("canvas");
    canvas.width = w;
    canvas.height = h;
    const ctx = canvas.getContext("2d");
    if (!ctx) return null;
    ctx.drawImage(img, 0, 0, w, h);
    const dataUrl = canvas.toDataURL("image/jpeg", 0.82);
    return {
      id: `img-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`,
      name: file.name || "screenshot.jpg",
      mimeType: "image/jpeg",
      dataUrl,
    };
  } finally {
    URL.revokeObjectURL(objectUrl);
  }
}

export function ReportBugDialog({
  open,
  initialScreenshot,
  initialDiagnostics,
  returnFocusRef,
  onClose,
}: {
  open: boolean;
  initialScreenshot: BugAttachment | null;
  initialDiagnostics: BugDiagnosticsSnapshot | null;
  returnFocusRef: RefObject<HTMLElement | null>;
  onClose: () => void;
}): ReactElement {
  const { state, services } = useAccount();
  const [category, setCategory] = useState<BugCategory | null>(null);
  const [description, setDescription] = useState("");
  const [attachments, setAttachments] = useState<BugAttachment[]>([]);
  const [dragging, setDragging] = useState(false);
  const [submitting, setSubmitting] = useState(false);
  const fileInputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (!open) return;
    setCategory(null);
    setDescription("");
    setAttachments(initialScreenshot ? [initialScreenshot] : []);
    setDragging(false);
    setSubmitting(false);
  }, [open, initialScreenshot]);

  const addFiles = async (files: readonly File[]) => {
    const remaining = MAX_ATTACHMENTS - attachments.length;
    if (remaining <= 0) {
      toast.error(`You can attach up to ${MAX_ATTACHMENTS} images.`);
      return;
    }
    const imageFiles = files.filter((f) => f.type.startsWith("image/")).slice(0, remaining);
    if (imageFiles.length === 0) {
      toast.error("Choose a PNG, JPG, or WebP image.");
      return;
    }
    const converted = (await Promise.all(imageFiles.map(fileToAttachment))).filter(
      (item): item is BugAttachment => item !== null,
    );
    if (converted.length > 0) {
      setAttachments((prev) => [...prev, ...converted].slice(0, MAX_ATTACHMENTS));
    }
  };

  const onFileChange = (event: ChangeEvent<HTMLInputElement>) => {
    const files = event.target.files ? Array.from(event.target.files) : [];
    event.target.value = "";
    if (files.length > 0) void addFiles(files);
  };

  const onDrop = (event: DragEvent<HTMLButtonElement>) => {
    event.preventDefault();
    setDragging(false);
    const files = Array.from(event.dataTransfer.files);
    if (files.length > 0) void addFiles(files);
  };

  const onPaste = (event: ClipboardEvent<HTMLDivElement>) => {
    const files = Array.from(event.clipboardData.files);
    if (files.some((f) => f.type.startsWith("image/"))) {
      event.preventDefault();
      void addFiles(files);
    }
  };

  const handleSubmit = async () => {
    const trimmed = description.trim();
    if (!trimmed) {
      toast.error("Describe what happened before sending.");
      return;
    }
    if (
      state.status !== "ready" ||
      state.session.state === "needs_registration" ||
      !services
    ) {
      toast.error("Sign in to send a bug report.");
      return;
    }
    setSubmitting(true);
    try {
      const diagnostics = initialDiagnostics ?? collectBugDiagnostics();
      const bearer = await ownerBearer(services, state.session);
      const res = await services.api.submitBugReport(bearer, {
        category: category ?? "other",
        description: trimmed,
        route: diagnostics.route,
        diagnostics,
        attachments: attachments.map((att) => ({
          name: att.name,
          mimeType: att.mimeType,
          dataUrl: att.dataUrl,
          ...(att.autoCaptured ? { autoCaptured: true } : {}),
        })),
      });
      if (res.status === "success") {
        toast.success("Bug report sent.");
        onClose();
      } else {
        toast.error(
          res.status === "fail"
            ? friendlyFailMessage(res.data, "Couldn’t send bug report.")
            : friendlyErrorMessage(res.message, "Couldn’t send bug report."),
        );
      }
    } catch {
      toast.error("Couldn’t connect. Check your connection and try again.");
    } finally {
      setSubmitting(false);
    }
  };

  const actions = (
    <div className={s.footer}>
      <p className={s.note}>
        Includes current page and recent error logs automatically.
      </p>
      <div className={s.footerActions}>
        <button
          type="button"
          className={s.cancelBtn}
          disabled={submitting}
          onClick={onClose}
        >
          Cancel
        </button>
        <button
          type="button"
          className={s.submitBtn}
          disabled={submitting || !description.trim()}
          onClick={() => void handleSubmit()}
        >
          {submitting ? (
            <LoaderCircle className={s.spinner} aria-label="Sending" />
          ) : (
            "Send report"
          )}
        </button>
      </div>
    </div>
  );

  return (
    <Dialog
      open={open}
      title="Report a bug"
      returnFocusRef={returnFocusRef}
      busy={submitting}
      onClose={onClose}
      actions={actions}
    >
      <div className={s.body} onPaste={onPaste}>
        <div className={s.section}>
          <span className={s.label}>Category</span>
          <div className={s.chips} role="group" aria-label="Bug category">
            {BUG_CATEGORIES.map((item) => (
              <button
                key={item.id}
                type="button"
                className={s.chip}
                aria-pressed={category === item.id}
                disabled={submitting}
                onClick={() =>
                  setCategory((prev) => (prev === item.id ? null : item.id))
                }
              >
                {item.label}
              </button>
            ))}
          </div>
        </div>

        <div className={s.section}>
          <label className={s.label} htmlFor="report-bug-description">
            What happened?
          </label>
          <textarea
            id="report-bug-description"
            className={s.textarea}
            placeholder="Describe what went wrong and what you expected…"
            value={description}
            disabled={submitting}
            maxLength={5000}
            onChange={(event) => setDescription(event.target.value)}
          />
        </div>

        <div className={s.section}>
          <input
            ref={fileInputRef}
            type="file"
            accept="image/png,image/jpeg,image/webp"
            multiple
            hidden
            onChange={onFileChange}
          />
          <button
            type="button"
            className={s.attachDrop}
            data-dragging={dragging || undefined}
            disabled={submitting || attachments.length >= MAX_ATTACHMENTS}
            onClick={() => fileInputRef.current?.click()}
            onDragOver={(event) => {
              event.preventDefault();
              setDragging(true);
            }}
            onDragLeave={() => setDragging(false)}
            onDrop={onDrop}
          >
            <span className={s.attachLeft}>
              <ImagePlus className={s.attachIcon} aria-hidden="true" />
              <span>Attach or paste images</span>
            </span>
            <span className={s.attachHint}>
              {`${attachments.length}/${MAX_ATTACHMENTS}`}
            </span>
          </button>

          {attachments.length > 0 && (
            <div className={s.thumbs}>
              {attachments.map((att) => (
                <div key={att.id} className={s.thumb} title={att.name}>
                  <img
                    className={s.thumbImg}
                    src={att.dataUrl}
                    alt={att.name}
                  />
                  <button
                    type="button"
                    className={s.thumbRemove}
                    aria-label={`Remove ${att.name}`}
                    disabled={submitting}
                    onClick={() =>
                      setAttachments((prev) =>
                        prev.filter((item) => item.id !== att.id),
                      )
                    }
                  >
                    <X className={s.thumbRemoveIcon} aria-hidden="true" />
                  </button>
                </div>
              ))}
            </div>
          )}
        </div>
      </div>
    </Dialog>
  );
}
