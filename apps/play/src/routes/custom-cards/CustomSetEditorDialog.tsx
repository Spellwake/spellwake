import {
  useRef,
  type ChangeEvent,
  type CSSProperties,
  type ReactElement,
} from "react";
import { Upload, X } from "@spellwake/ui/icons";
import { ActionButton, Dialog, TextField } from "@spellwake/ui";
import type {
  CustomTokenRule,
  EngineHookRule,
  KeywordMacroRule,
} from "@spellwake/application-contracts";
import {
  BUILTIN_SET_ICONS,
  PICKER_BUILTIN_SET_ICONS,
  type BuiltinSetIconId,
} from "./custom-sets-store";
import * as stage from "../../components/stage-dialog.css";
import * as cards from "./custom-cards.css";
import * as s from "./custom-set-editor.css";

export interface CustomSetEditorDialogProps {
  open: boolean;
  isEditing: boolean;
  name: string;
  code: string;
  iconKind: "builtin" | "upload";
  builtinIcon: BuiltinSetIconId;
  uploadedIcon: string | null;
  creatureTypes: string[];
  customSubtypes: string[];
  customTokens: CustomTokenRule[];
  keywordMacros: KeywordMacroRule[];
  engineHooks: EngineHookRule[];
  onNameChange: (value: string) => void;
  onCodeChange: (value: string) => void;
  onIconKindChange: (kind: "builtin" | "upload") => void;
  onBuiltinIconChange: (id: BuiltinSetIconId) => void;
  onUploadIconChange: (e: ChangeEvent<HTMLInputElement>) => void;
  onRemoveCreatureType: (typeName: string) => void;
  onRemoveCustomSubtype: (subName: string) => void;
  onRemoveCustomToken: (index: number) => void;
  onRemoveKeywordMacro: (index: number) => void;
  onRemoveEngineHook: (index: number) => void;
  onClose: () => void;
  onSave: () => void;
}

const RARITY_PREVIEW_ITEMS = [
  { key: "common", label: "C", fill: "#d8dce3" },
  { key: "uncommon", label: "U", fill: "#9eb2c7" },
  { key: "rare", label: "R", fill: "#d4ab48" },
  { key: "mythic", label: "M", fill: "#dc5e28" },
] as const;

/** A set symbol in the surrounding ink, from an uploaded file or a built-in path. */
function SetSymbol({
  uploadUrl,
  path,
  fill,
}: {
  uploadUrl: string | null;
  path: string;
  fill?: string;
}): ReactElement {
  const ink: CSSProperties = fill ? { color: fill } : {};
  return uploadUrl ? (
    <span
      aria-hidden="true"
      className={s.symbolMask}
      style={{
        ...ink,
        WebkitMaskImage: `url("${uploadUrl}")`,
        maskImage: `url("${uploadUrl}")`,
      }}
    />
  ) : (
    <svg
      viewBox="0 0 24 24"
      fill="currentColor"
      className={s.symbol}
      style={ink}
      aria-hidden="true"
    >
      <path d={path} fillRule="evenodd" />
    </svg>
  );
}

function PluginRule({
  kind,
  text,
  removeLabel,
  onRemove,
}: {
  kind: string;
  text: string;
  removeLabel: string;
  onRemove: () => void;
}): ReactElement {
  return (
    <div className={s.rule}>
      <span className={s.ruleText}>
        <span className={s.ruleKind}>{kind}</span>
        {text}
      </span>
      <button
        type="button"
        className={s.removeRule}
        aria-label={removeLabel}
        onClick={onRemove}
      >
        <X size={13} aria-hidden="true" />
      </button>
    </div>
  );
}

function engineHookSummary(hook: EngineHookRule): string {
  return hook.kind === "spliceOntoActivatedAbility"
    ? `${hook.keyword || "splice"} onto ${hook.sourceSubtype || "ability"}`
    : hook.kind === "tableActionTrigger"
      ? `${hook.clausePrefix || "trigger"}${hook.effectOracle ? ` -> ${hook.effectOracle}` : ""}`
      : `${hook.clausePrefix || "win_replacement"}${hook.matchCardType ? ` (${hook.matchCardType})` : ""}`;
}

/** New and edit custom set: the set as it will print, beside the fields that name it. */
export function CustomSetEditorDialog({
  open,
  isEditing,
  name,
  code,
  iconKind,
  builtinIcon,
  uploadedIcon,
  creatureTypes,
  customSubtypes,
  customTokens,
  keywordMacros,
  engineHooks,
  onNameChange,
  onCodeChange,
  onIconKindChange,
  onBuiltinIconChange,
  onUploadIconChange,
  onRemoveCreatureType,
  onRemoveCustomSubtype,
  onRemoveCustomToken,
  onRemoveKeywordMacro,
  onRemoveEngineHook,
  onClose,
  onSave,
}: CustomSetEditorDialogProps): ReactElement {
  const fileInputRef = useRef<HTMLInputElement | null>(null);
  const totalPluginRules =
    creatureTypes.length +
    customSubtypes.length +
    customTokens.length +
    keywordMacros.length +
    engineHooks.length;

  const activeBuiltinIcon =
    BUILTIN_SET_ICONS.find((entry) => entry.id === builtinIcon) ??
    PICKER_BUILTIN_SET_ICONS[0]!;
  const activeBuiltinPath = activeBuiltinIcon.svgPath;
  const activeUpload = iconKind === "upload" ? uploadedIcon : null;
  const canSave =
    name.trim().length > 0 &&
    code.trim().replace(/[^A-Z0-9]/gi, "").length > 0;

  return (
    <Dialog
      open={open}
      chrome="bare"
      className={s.dialog}
      title={isEditing ? "Edit custom set" : "New custom set"}
      onClose={onClose}
    >
      <div className={s.split}>
        <div className={s.showcase}>
          <span className={stage.glow} aria-hidden="true" />
          <div className={s.hero}>
            <SetSymbol uploadUrl={activeUpload} path={activeBuiltinPath} />
          </div>
          {/* The fields beside it already announce the name and code. */}
          <div className={s.identity} aria-hidden="true">
            <div
              className={s.setName}
              data-empty={name.trim() ? undefined : "true"}
            >
              {name.trim() || "Untitled"}
            </div>
            <div className={`${stage.eyebrow} ${s.setCode}`}>{code}</div>
          </div>
          <div className={s.rarities} role="group" aria-label="Rarity preview">
            {RARITY_PREVIEW_ITEMS.map((r) => (
              <span key={r.key} className={s.rarity} title={r.key}>
                <SetSymbol
                  uploadUrl={activeUpload}
                  path={activeBuiltinPath}
                  fill={r.fill}
                />
                <span className={s.rarityLabel}>{r.label}</span>
              </span>
            ))}
          </div>
        </div>

        <div className={s.controls}>
          {/* The dialog already carries this name for assistive technology. */}
          <div className={stage.title} aria-hidden="true">
            {isEditing ? "Edit custom set" : "New custom set"}
          </div>
          <div className={s.names}>
            <TextField
              id="cs-name"
              label="Set name"
              placeholder="Quzzar's Horizons"
              value={name}
              onValueChange={onNameChange}
            />
            <TextField
              id="cs-code"
              label="Set code"
              placeholder="QZH"
              value={code}
              onValueChange={(v) => onCodeChange(v.toUpperCase().slice(0, 5))}
            />
          </div>

          <div className={s.section}>
            <span className={s.sectionLabel}>Set symbol</span>
            <input
              ref={fileInputRef}
              type="file"
              accept="image/svg+xml,image/png,image/webp"
              hidden
              onChange={onUploadIconChange}
            />
            <div className={s.symbols} role="group" aria-label="Set symbol">
              <button
                type="button"
                className={cards.iconUploadChoice}
                data-has-upload={uploadedIcon ? "true" : "false"}
                data-selected={activeUpload ? "true" : "false"}
                aria-pressed={uploadedIcon ? Boolean(activeUpload) : undefined}
                aria-label={
                  uploadedIcon
                    ? iconKind === "upload"
                      ? "Replace custom set symbol"
                      : "Use uploaded custom set symbol"
                    : "Upload custom set symbol"
                }
                title={
                  uploadedIcon
                    ? iconKind === "upload"
                      ? "Click to replace custom symbol"
                      : "Use uploaded custom symbol"
                    : "Upload custom SVG or PNG symbol"
                }
                onClick={() => {
                  if (!uploadedIcon || iconKind === "upload") {
                    fileInputRef.current?.click();
                  } else {
                    onIconKindChange("upload");
                  }
                }}
              >
                {uploadedIcon ? (
                  <>
                    <SetSymbol uploadUrl={uploadedIcon} path="" />
                    <span
                      className={cards.iconUploadHoverOverlay}
                      aria-hidden="true"
                    >
                      <Upload size={16} />
                    </span>
                  </>
                ) : (
                  <Upload size={18} aria-hidden="true" />
                )}
              </button>
              {PICKER_BUILTIN_SET_ICONS.map((icon) => {
                const selected =
                  iconKind === "builtin" && builtinIcon === icon.id;
                return (
                  <button
                    key={icon.id}
                    type="button"
                    className={cards.iconChoice}
                    data-selected={selected}
                    aria-pressed={selected}
                    aria-label={icon.label}
                    onClick={() => {
                      onIconKindChange("builtin");
                      onBuiltinIconChange(icon.id);
                    }}
                  >
                    <SetSymbol uploadUrl={null} path={icon.svgPath} />
                  </button>
                );
              })}
            </div>
          </div>

          {totalPluginRules > 0 && (
            <div className={s.section}>
              <span className={s.sectionLabel}>Rules Engine Plugin</span>
              <div className={s.rules}>
                {creatureTypes.map((typeName) => (
                  <PluginRule
                    key={`ct:${typeName}`}
                    kind="creature_type"
                    text={typeName}
                    removeLabel={`Remove creature type ${typeName}`}
                    onRemove={() => onRemoveCreatureType(typeName)}
                  />
                ))}
                {customSubtypes.map((subName) => (
                  <PluginRule
                    key={`sub:${subName}`}
                    kind="subtype"
                    text={subName}
                    removeLabel={`Remove subtype ${subName}`}
                    onRemove={() => onRemoveCustomSubtype(subName)}
                  />
                ))}
                {customTokens.map((tok, idx) => (
                  <PluginRule
                    key={`tok:${idx}`}
                    kind="token"
                    text={`${tok.name}${tok.definition ? ` = ${tok.definition}` : ""}`}
                    removeLabel={`Remove token ${tok.name || idx + 1}`}
                    onRemove={() => onRemoveCustomToken(idx)}
                  />
                ))}
                {keywordMacros.map((macro, idx) => (
                  <PluginRule
                    key={`kw:${idx}`}
                    kind="keyword"
                    text={`${macro.keyword}${macro.parameter ? ` ${macro.parameter}` : ""}${macro.expansion ? ` -> ${macro.expansion}` : ""}`}
                    removeLabel={`Remove keyword ${macro.keyword || idx + 1}`}
                    onRemove={() => onRemoveKeywordMacro(idx)}
                  />
                ))}
                {engineHooks.map((hook, idx) => (
                  <PluginRule
                    key={`hook:${idx}`}
                    kind="hook"
                    text={engineHookSummary(hook)}
                    removeLabel={`Remove engine hook ${idx + 1}`}
                    onRemove={() => onRemoveEngineHook(idx)}
                  />
                ))}
              </div>
            </div>
          )}

          <div className={stage.actions}>
            <ActionButton
              treatment="form"
              emphasis="primary"
              className={stage.action}
              disabled={!canSave}
              onClick={onSave}
            >
              {isEditing ? "Save" : "Create"}
            </ActionButton>
            <ActionButton
              treatment="form"
              className={stage.action}
              onClick={onClose}
            >
              Cancel
            </ActionButton>
          </div>
        </div>
      </div>
    </Dialog>
  );
}
