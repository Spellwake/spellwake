import { useEffect, useMemo, useRef, useState } from "react";
import { atom, useAtomValue, useStore } from "jotai";
import { socialMessageBodySchema } from "@spellwake/application-contracts";
import { useAccount } from "../auth/AccountProvider";
import { createSocialDraft } from "./social-journal";

const emptyDraftAtom = atom({ status: "empty" } as const);
type LocalDraft = { key: string; text: string };

/** Immediate typing with fenced durable writes; a confirmed send clears only its unchanged text. */
export function useSocialDraft(conversationId: string | null) {
  const { state, services, isCurrentSession } = useAccount();
  const owner =
    state.status === "ready" && state.session.state !== "needs_registration"
      ? state.session
      : null;
  const atoms = useStore();
  const cell = useMemo(
    () =>
      owner && services && conversationId
        ? createSocialDraft(
            services.api.origin,
            owner.accountId,
            owner.subjectId,
            conversationId,
            () => window.localStorage,
          )
        : null,
    [services, owner?.accountId, owner?.subjectId, conversationId],
  );
  const durable = useAtomValue(cell?.stateAtom ?? emptyDraftAtom);
  const key = cell?.key ?? "";
  const keyRef = useRef(key);
  keyRef.current = key;
  const [local, setLocal] = useState<LocalDraft | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [saving, setSaving] = useState<string | null>(null);
  const pending = useRef(new Map<string, number>());
  const debounceTimerRef = useRef<number | null>(null);
  const pendingSaveRef = useRef<{
    cell: NonNullable<typeof cell>;
    owner: NonNullable<typeof owner>;
    key: string;
    text: string;
  } | null>(null);
  const lastCommittedTextRef = useRef<Map<string, string>>(new Map());
  const isCurrentSessionRef = useRef(isCurrentSession);
  isCurrentSessionRef.current = isCurrentSession;

  const commitSave = (entry: {
    cell: NonNullable<typeof cell>;
    owner: NonNullable<typeof owner>;
    key: string;
    text: string;
  }) => {
    const {
      cell: targetCell,
      owner: targetOwner,
      key: targetKey,
      text: targetText,
    } = entry;
    if (!isCurrentSessionRef.current(targetOwner)) return;
    pending.current.set(targetKey, (pending.current.get(targetKey) ?? 0) + 1);
    setSaving(targetKey);
    void atoms
      .set(targetCell.saveAtom, targetText)
      .then((value) => {
        if (!value) throw new Error("Draft write was not confirmed.");
        lastCommittedTextRef.current.set(targetKey, value.text);
      })
      .catch(() => {
        console.warn("social_draft code=save_unconfirmed");
        if (isCurrentSessionRef.current(targetOwner)) setError(targetKey);
      })
      .finally(() => {
        const remaining = (pending.current.get(targetKey) ?? 1) - 1;
        pending.current.set(targetKey, remaining);
        if (remaining !== 0 || !isCurrentSessionRef.current(targetOwner)) return;
        setSaving((current) => (current === targetKey ? null : current));
        const latest = atoms.get(targetCell.stateAtom);
        if (latest.status === "saved") {
          setLocal((current) =>
            current?.key === targetKey && pendingSaveRef.current?.key !== targetKey
              ? { key: targetKey, text: latest.value.text }
              : current,
          );
        }
      });
  };
  const commitSaveRef = useRef(commitSave);
  commitSaveRef.current = commitSave;

  const flushPendingSave = () => {
    if (debounceTimerRef.current !== null) {
      window.clearTimeout(debounceTimerRef.current);
      debounceTimerRef.current = null;
    }
    const next = pendingSaveRef.current;
    if (next) {
      pendingSaveRef.current = null;
      commitSaveRef.current(next);
    }
  };

  useEffect(() => {
    const onHide = () => {
      if (document.hidden) flushPendingSave();
    };
    window.addEventListener("pagehide", flushPendingSave);
    document.addEventListener("visibilitychange", onHide);
    return () => {
      window.removeEventListener("pagehide", flushPendingSave);
      document.removeEventListener("visibilitychange", onHide);
      flushPendingSave();
    };
  }, [key]);

  useEffect(() => {
    if (durable.status === "unavailable") return;
    if (durable.status === "saved") {
      lastCommittedTextRef.current.set(key, durable.value.text);
    } else if (durable.status === "empty") {
      lastCommittedTextRef.current.delete(key);
    }
    if (pendingSaveRef.current?.key === key) return;
    if ((pending.current.get(key) ?? 0) === 0)
      setLocal({
        key,
        text: durable.status === "saved" ? durable.value.text : "",
      });
  }, [key, durable]);
  const text =
    local?.key === key
      ? local.text
      : durable.status === "saved"
        ? durable.value.text
        : "";
  function change(text: string) {
    if (!cell || !owner || !isCurrentSession(owner)) return;
    if (Array.from(text).length > 4000) return;
    setLocal({ key, text });
    setError(null);
    pendingSaveRef.current = { cell, owner, key, text };
    if (debounceTimerRef.current !== null) {
      window.clearTimeout(debounceTimerRef.current);
    }
    debounceTimerRef.current = window.setTimeout(() => {
      debounceTimerRef.current = null;
      const queued = pendingSaveRef.current;
      if (queued) {
        pendingSaveRef.current = null;
        commitSaveRef.current(queued);
      }
    }, 350);
  }
  async function clearSent(expected: string, overrideConversationId?: string | null) {
    if (!owner || !services || !isCurrentSessionRef.current(owner)) return;
    const targetCell =
      overrideConversationId && overrideConversationId !== conversationId
        ? createSocialDraft(
            services.api.origin,
            owner.accountId,
            owner.subjectId,
            overrideConversationId,
            () => window.localStorage,
          )
        : cell;
    if (!targetCell) return;
    const targetKey = targetCell.key;
    const matchesPending =
      pendingSaveRef.current?.key === targetKey &&
      pendingSaveRef.current.text === expected;
    if (matchesPending) {
      if (debounceTimerRef.current !== null) {
        window.clearTimeout(debounceTimerRef.current);
        debounceTimerRef.current = null;
      }
      pendingSaveRef.current = null;
      if (isCurrentSessionRef.current(owner)) {
        setLocal((current) =>
          current?.key === targetKey && current.text === expected
            ? { key: targetKey, text: "" }
            : current,
        );
      }
      const priorDurable = lastCommittedTextRef.current.get(targetKey);
      if (priorDurable !== undefined) {
        const clearedPrior = await atoms.set(
          targetCell.clearIfTextAtom,
          priorDurable,
        );
        if (clearedPrior) lastCommittedTextRef.current.delete(targetKey);
      }
      return;
    }
    const cleared = await atoms.set(targetCell.clearIfTextAtom, expected);
    if (cleared) {
      lastCommittedTextRef.current.delete(targetKey);
      if (isCurrentSessionRef.current(owner)) {
        setLocal((current) =>
          current?.key === targetKey && current.text === expected
            ? { key: targetKey, text: "" }
            : current,
        );
      }
    } else if (isCurrentSessionRef.current(owner) && keyRef.current === targetKey) {
      setLocal((current) =>
        current?.key === targetKey && current.text === expected
          ? { key: targetKey, text: "" }
          : current,
      );
    }
  }
  return {
    text,
    change,
    clearSent,
    isSaving: saving === key && key !== "",
    isUnavailable: durable.status === "unavailable" || error === key,
    isValid: socialMessageBodySchema.safeParse(text).success,
  };
}
