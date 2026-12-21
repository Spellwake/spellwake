import { useRef, type ChangeEvent, type ReactElement } from "react";
import { Upload } from "@spellwake/ui/icons";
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
import * as s from "./custom-cards.css";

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
  const canSave =
    name.trim().length > 0 &&
    code.trim().replace(/[^A-Z0-9]/gi, "").length > 0;

  return (
    <Dialog
      open={open}
      title={isEditing ? "Edit custom set" : "New custom set"}
      onClose={onClose}
      actions={
        <>
          <ActionButton treatment="compact-form" onClick={onClose}>
            Cancel
          </ActionButton>
          <ActionButton
            treatment="compact-form"
            emphasis="primary"
            disabled={!canSave}
            onClick={onSave}
          >
            {isEditing ? "Save" : "Create"}
          </ActionButton>
        </>
      }
    >
      <div style={{ display: "flex", flexDirection: "column", gap: "16px" }}>
        <div className={s.fieldRow2}>
          <div className={s.fieldGroup}>
            <label className={s.fieldLabel} htmlFor="cs-name">
              Set name
            </label>
            <TextField
              id="cs-name"
              label="Set name"
              hideLabel
              treatment="compact-form"
              placeholder="Quzzar's Horizons"
              value={name}
              onValueChange={onNameChange}
            />
          </div>
          <div className={s.fieldGroup}>
            <label className={s.fieldLabel} htmlFor="cs-code">
              Set code
            </label>
            <TextField
              id="cs-code"
              label="Set code"
              hideLabel
              treatment="compact-form"
              placeholder="QZH"
              value={code}
              onValueChange={(v) => onCodeChange(v.toUpperCase().slice(0, 5))}
            />
          </div>
        </div>

        <div className={s.fieldGroup}>
          <span className={s.fieldLabel}>Set symbol</span>
          <input
            ref={fileInputRef}
            type="file"
            accept="image/svg+xml,image/png,image/webp"
            hidden
            onChange={onUploadIconChange}
          />
          <div className={s.setSymbolBlock}>
            <div className={s.iconPickerGrid}>
              <button
                type="button"
                className={s.iconUploadChoice}
                data-has-upload={uploadedIcon ? "true" : "false"}
                data-selected={
                  iconKind === "upload" && Boolean(uploadedIcon)
                    ? "true"
                    : "false"
                }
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
                    <span
                      aria-hidden="true"
                      style={{
                        width: "24px",
                        height: "24px",
                        backgroundColor: "#e8dcc4",
                        WebkitMaskImage: `url("${uploadedIcon}")`,
                        maskImage: `url("${uploadedIcon}")`,
                        WebkitMaskRepeat: "no-repeat",
                        maskRepeat: "no-repeat",
                        WebkitMaskPosition: "center",
                        maskPosition: "center",
                        WebkitMaskSize: "contain",
                        maskSize: "contain",
                        display: "block",
                      }}
                    />
                    <span
                      className={s.iconUploadHoverOverlay}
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
                    className={s.iconChoice}
                    data-selected={selected}
                    aria-label={icon.label}
                    onClick={() => {
                      onIconKindChange("builtin");
                      onBuiltinIconChange(icon.id);
                    }}
                  >
                    <svg
                      viewBox="0 0 24 24"
                      width={24}
                      height={24}
                      fill="#e8dcc4"
                      aria-hidden="true"
                    >
                      <path d={icon.svgPath} fillRule="evenodd" />
                    </svg>
                  </button>
                );
              })}
            </div>
            <div className={s.customSymbolCard} aria-label="Rarity preview">
              <div className={s.rarityPreviewGrid}>
                {RARITY_PREVIEW_ITEMS.map((r) => (
                  <span
                    key={r.key}
                    className={s.rarityPreviewItem}
                    title={r.key}
                  >
                    {iconKind === "upload" && uploadedIcon ? (
                      <span
                        style={{
                          width: "16px",
                          height: "16px",
                          backgroundColor: r.fill,
                          WebkitMaskImage: `url("${uploadedIcon}")`,
                          maskImage: `url("${uploadedIcon}")`,
                          WebkitMaskRepeat: "no-repeat",
                          maskRepeat: "no-repeat",
                          WebkitMaskPosition: "center",
                          maskPosition: "center",
                          WebkitMaskSize: "contain",
                          maskSize: "contain",
                          display: "block",
                          flexShrink: 0,
                        }}
                      />
                    ) : (
                      <svg
                        viewBox="0 0 24 24"
                        width={16}
                        height={16}
                        fill={r.fill}
                        aria-hidden="true"
                      >
                        <path fillRule="evenodd" d={activeBuiltinPath} />
                      </svg>
                    )}
                    <span className={s.rarityPreviewLabel}>{r.label}</span>
                  </span>
                ))}
              </div>
            </div>
          </div>
        </div>

        {totalPluginRules > 0 && (
          <div className={s.pluginSection}>
            <span className={s.fieldLabel}>Rules Engine Plugin</span>
            <div className={s.pluginWell}>
              <div className={s.pluginCodeList}>
                {creatureTypes.map((typeName) => (
                  <div key={`ct:${typeName}`} className={s.pluginCodeRow}>
                    <span className={s.pluginCodeText}>
                      <span className={s.pluginCodeKind}>creature_type</span>
                      {typeName}
                    </span>
                    <button
                      type="button"
                      className={s.pluginRowRemove}
                      aria-label={`Remove creature type ${typeName}`}
                      onClick={() => onRemoveCreatureType(typeName)}
                    >
                      ×
                    </button>
                  </div>
                ))}
                {customSubtypes.map((subName) => (
                  <div key={`sub:${subName}`} className={s.pluginCodeRow}>
                    <span className={s.pluginCodeText}>
                      <span className={s.pluginCodeKind}>subtype</span>
                      {subName}
                    </span>
                    <button
                      type="button"
                      className={s.pluginRowRemove}
                      aria-label={`Remove subtype ${subName}`}
                      onClick={() => onRemoveCustomSubtype(subName)}
                    >
                      ×
                    </button>
                  </div>
                ))}
                {customTokens.map((tok, idx) => (
                  <div key={`tok:${idx}`} className={s.pluginCodeRow}>
                    <span className={s.pluginCodeText}>
                      <span className={s.pluginCodeKind}>token</span>
                      {tok.name}
                      {tok.definition ? ` = ${tok.definition}` : ""}
                    </span>
                    <button
                      type="button"
                      className={s.pluginRowRemove}
                      aria-label={`Remove token ${tok.name || idx + 1}`}
                      onClick={() => onRemoveCustomToken(idx)}
                    >
                      ×
                    </button>
                  </div>
                ))}
                {keywordMacros.map((macro, idx) => (
                  <div key={`kw:${idx}`} className={s.pluginCodeRow}>
                    <span className={s.pluginCodeText}>
                      <span className={s.pluginCodeKind}>keyword</span>
                      {macro.keyword}
                      {macro.parameter ? ` ${macro.parameter}` : ""}
                      {macro.expansion ? ` -> ${macro.expansion}` : ""}
                    </span>
                    <button
                      type="button"
                      className={s.pluginRowRemove}
                      aria-label={`Remove keyword ${macro.keyword || idx + 1}`}
                      onClick={() => onRemoveKeywordMacro(idx)}
                    >
                      ×
                    </button>
                  </div>
                ))}
                {engineHooks.map((hook, idx) => {
                  const summary =
                    hook.kind === "spliceOntoActivatedAbility"
                      ? `${hook.keyword || "splice"} onto ${hook.sourceSubtype || "ability"}`
                      : hook.kind === "tableActionTrigger"
                        ? `${hook.clausePrefix || "trigger"}${hook.effectOracle ? ` -> ${hook.effectOracle}` : ""}`
                        : `${hook.clausePrefix || "win_replacement"}${hook.matchCardType ? ` (${hook.matchCardType})` : ""}`;
                  return (
                    <div key={`hook:${idx}`} className={s.pluginCodeRow}>
                      <span className={s.pluginCodeText}>
                        <span className={s.pluginCodeKind}>hook</span>
                        {summary}
                      </span>
                      <button
                        type="button"
                        className={s.pluginRowRemove}
                        aria-label={`Remove engine hook ${idx + 1}`}
                        onClick={() => onRemoveEngineHook(idx)}
                      >
                        ×
                      </button>
                    </div>
                  );
                })}
              </div>
            </div>
          </div>
        )}
      </div>
    </Dialog>
  );
}
