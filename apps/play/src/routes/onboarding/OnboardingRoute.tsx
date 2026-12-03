import { useCallback, useEffect, useRef, useState, type ReactElement } from "react";
import { Navigate, useNavigate, useSearchParams } from "react-router-dom";
import { toast } from "@spellwake/ui";
import type {
  FoundationsHalfColor,
  OnboardingReferralSource,
} from "@spellwake/application-contracts";
import { useAccount } from "../../auth/AccountProvider";
import { registrationProblem, usernameProblem } from "../../auth/entry-flow";
import { ownerBearer } from "../../data/account";
import { useConnectedOnboarding } from "../../play/connected-onboarding";
import {
  ReferralStepScreen,
  StarterDeckStepScreen,
  TwoModesStepScreen,
  UsernameStepScreen,
  type OnboardingStep,
} from "./OnboardingScreens";

/**
 * Quick 4-step account onboarding flow:
 * 1. Username (if account not yet registered)
 * 2. Two Ways to Play (Open Play vs Collection Play)
 * 3. Pick 2-of-5 Foundations Welcome Half-Decks (Collection Play)
 * 4. How did you hear about Spellwake? (skippable)
 */
export function OnboardingRoute(): ReactElement | null {
  const { state, services, refresh } = useAccount();
  const navigate = useNavigate();
  const [searchParams] = useSearchParams();
  const onboarding = useConnectedOnboarding();
  const devPreviewStep = import.meta.env.DEV
    ? (searchParams.get("step") as OnboardingStep | null)
    : null;

  const [step, setStep] = useState<OnboardingStep>(devPreviewStep ?? "username");
  const [username, setUsername] = useState("");
  const [usernameError, setUsernameError] = useState<string | null>(null);
  const [isCreating, setIsCreating] = useState(false);
  const [focusField, setFocusField] = useState(0);
  const [selectedColors, setSelectedColors] = useState<FoundationsHalfColor[]>(
    [],
  );
  const [referral, setReferral] = useState<OnboardingReferralSource | null>(
    null,
  );
  const [referralDetail, setReferralDetail] = useState("");
  const inFlight = useRef(false);

  const hasAccount =
    state.status === "ready" && state.session.accountId !== null;

  // Automatically advance past Step 1 once an account exists, and skip Step 3
  // if the starter deck was already claimed in an earlier session.
  useEffect(() => {
    if (devPreviewStep) {
      setStep(devPreviewStep);
      return;
    }
    if (!hasAccount) {
      setStep("username");
      return;
    }
    if (step === "username") {
      setStep("modes");
    }
  }, [hasAccount, step, devPreviewStep]);

  useEffect(() => {
    if (onboarding.state.status !== "ready") return;
    if (onboarding.state.data.completed) {
      void navigate("/collection/decks", { replace: true });
      return;
    }
    if (onboarding.state.data.starterDeckClaim && step === "starter") {
      setStep("referral");
    }
  }, [onboarding.state, step, navigate]);

  const createAccount = useCallback(async (): Promise<void> => {
    if (state.status !== "ready" || !services) return;
    const problem = usernameProblem(username);
    if (problem) {
      setUsernameError(problem);
      setFocusField((value) => value + 1);
      return;
    }
    if (inFlight.current) return;
    inFlight.current = true;
    setIsCreating(true);
    try {
      const result = await services.api.register(
        await ownerBearer(services, state.session),
        username,
      );
      if (result.status === "success") {
        await refresh();
        setStep("modes");
        return;
      }
      const reason =
        result.status === "fail"
          ? registrationProblem(result.data)
          : { notice: "Couldn't create account." };
      if ("field" in reason) {
        setUsernameError(reason.field);
        setFocusField((value) => value + 1);
      } else {
        toast.error(reason.notice);
      }
    } catch {
      toast.error("Couldn't create account.");
    } finally {
      inFlight.current = false;
      setIsCreating(false);
    }
  }, [state, services, username, refresh]);

  const toggleColor = useCallback((color: FoundationsHalfColor): void => {
    setSelectedColors((current) => {
      if (current.includes(color)) {
        return current.filter((item) => item !== color);
      }
      if (current.length >= 2) {
        return [current[1]!, color];
      }
      return [...current, color];
    });
  }, []);

  const claimStarter = useCallback(async (): Promise<void> => {
    if (selectedColors.length !== 2) return;
    const pair: readonly [FoundationsHalfColor, FoundationsHalfColor] = [
      selectedColors[0]!,
      selectedColors[1]!,
    ];
    try {
      if (state.status === "unconfigured") {
        setStep("referral");
        return;
      }
      const claimed = await onboarding.claimStarterDeck(pair);
      if (claimed) {
        toast.success(
          claimed.deckName
            ? `${claimed.deckName} added to your Collection.`
            : "Starter deck added to your Collection.",
        );
      }
      setStep("referral");
    } catch (error) {
      toast.error(
        error instanceof Error
          ? error.message
          : "Couldn't claim your starter deck.",
      );
    }
  }, [selectedColors, state.status, onboarding]);

  const finishOnboarding = useCallback(
    async (skipped: boolean): Promise<void> => {
      try {
        if (state.status !== "unconfigured") {
          await onboarding.saveReferral(
            skipped
              ? { howHeard: null, detail: null }
              : {
                  howHeard: referral,
                  detail: referral === "other" ? referralDetail : null,
                },
          );
        }
        void navigate("/collection/decks", { replace: true });
      } catch (error) {
        toast.error(
          error instanceof Error
            ? error.message
            : "Couldn't finish onboarding.",
        );
      }
    },
    [state.status, onboarding, referral, referralDetail, navigate],
  );

  if (!devPreviewStep && state.status === "signed_out")
    return <Navigate to="/sign-in" replace />;
  if (
    !devPreviewStep &&
    state.status === "ready" &&
    state.session.state === "deletion_pending"
  ) {
    return <Navigate to="/sign-in" replace />;
  }

  if (step === "username" && state.status !== "unconfigured") {
    return (
      <UsernameStepScreen
        username={username}
        error={usernameError}
        isCreating={isCreating}
        focusField={focusField}
        onUsernameChange={(value) => {
          setUsername(value);
          setUsernameError(null);
        }}
        onSubmit={() => void createAccount()}
      />
    );
  }

  if (step === "modes" || (step === "username" && state.status === "unconfigured")) {
    return (
      <TwoModesStepScreen
        onContinue={() =>
          setStep(
            onboarding.state.status === "ready" &&
              onboarding.state.data.starterDeckClaim
              ? "referral"
              : "starter",
          )
        }
      />
    );
  }

  if (step === "starter") {
    return (
      <StarterDeckStepScreen
        selected={selectedColors}
        isClaiming={onboarding.isClaimingStarterDeck}
        onToggle={toggleColor}
        onBack={() => setStep("modes")}
        onConfirm={() => void claimStarter()}
      />
    );
  }

  return (
    <ReferralStepScreen
      selected={referral}
      detail={referralDetail}
      isSaving={onboarding.isSavingReferral}
      onSelect={setReferral}
      onDetailChange={setReferralDetail}
      onSkip={() => void finishOnboarding(true)}
      onFinish={() => void finishOnboarding(false)}
    />
  );
}
