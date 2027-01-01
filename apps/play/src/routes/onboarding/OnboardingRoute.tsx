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
  OnboardingStageShell,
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
  const devPreviewError = import.meta.env.DEV
    ? searchParams.get("error")
    : null;

  const [step, setStep] = useState<OnboardingStep>(devPreviewStep ?? "username");
  const [username, setUsername] = useState(
    import.meta.env.DEV ? (searchParams.get("name") ?? "") : "",
  );
  const [usernameError, setUsernameError] = useState<string | null>(
    devPreviewError,
  );
  const [isCreating, setIsCreating] = useState(false);
  const [focusField, setFocusField] = useState(0);
  const [selectedColors, setSelectedColors] = useState<FoundationsHalfColor[]>(
    [],
  );
  const [referral, setReferral] = useState<OnboardingReferralSource | null>(
    null,
  );
  const [referralDetail, setReferralDetail] = useState("");
  const [logoFlipOffset, setLogoFlipOffset] = useState(0);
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
    if (onboarding.state.data.completed && step !== "referral") {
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
        setStep("modes");
        void refresh();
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

  const hasStarterClaim =
    onboarding.state.status === "ready" &&
    Boolean(onboarding.state.data.starterDeckClaim);

  const confirmStarter = useCallback((): void => {
    if (selectedColors.length !== 2) return;
    // Defer the actual deck grant until "Enter Spellwake" so the user can freely go Back and adjust colors.
    setStep("referral");
  }, [selectedColors]);

  const finishOnboarding = useCallback(
    async (skipped: boolean): Promise<void> => {
      setLogoFlipOffset(1);
      if (state.status !== "unconfigured") {
        if (!hasStarterClaim && selectedColors.length === 2) {
          const pair: readonly [FoundationsHalfColor, FoundationsHalfColor] = [
            selectedColors[0]!,
            selectedColors[1]!,
          ];
          try {
            await onboarding.claimStarterDeck(pair);
          } catch (error: unknown) {
            setLogoFlipOffset(0);
            toast.error(
              error instanceof Error
                ? error.message
                : "Couldn't claim your starter decks. Please try again.",
            );
            return;
          }
        }
        try {
          await onboarding.saveReferral(
            skipped
              ? { howHeard: null, detail: null }
              : {
                  howHeard: referral,
                  detail: referral === "other" ? referralDetail : null,
                },
          );
        } catch (error: unknown) {
          setLogoFlipOffset(0);
          toast.error(
            error instanceof Error
              ? error.message
              : "Couldn’t finish onboarding right now. Please try again.",
          );
          return;
        }
      }
      void navigate("/collection/decks", { replace: true });
    },
    [
      state.status,
      hasStarterClaim,
      selectedColors,
      onboarding,
      referral,
      referralDetail,
      navigate,
    ],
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

  const activeStep: OnboardingStep =
    step === "username" && state.status === "unconfigured" ? "modes" : step;

  const meta: Record<OnboardingStep, { title: string; subtitle?: string }> = {
    username: {
      title: "Choose your username",
      subtitle: "Your public name across Open Play, Collection, and League.",
    },
    modes: {
      title: "Two ways to play. Both free forever.",
    },
    starter: {
      title: "Pick two starter halves",
      subtitle: "Combine two colors into two 60-card Collection decks.",
    },
    referral: {
      title: "How did you hear about Spellwake?",
      subtitle: "Optional, and it helps us find more players.",
    },
  };

  return (
    <OnboardingStageShell
      step={activeStep}
      logoFlipOffset={logoFlipOffset}
      title={meta[activeStep].title}
      {...(meta[activeStep].subtitle
        ? { subtitle: meta[activeStep].subtitle }
        : {})}
    >
      {activeStep === "username" ? (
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
      ) : activeStep === "modes" ? (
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
      ) : activeStep === "starter" ? (
        <StarterDeckStepScreen
          selected={selectedColors}
          isClaiming={false}
          onToggle={toggleColor}
          onBack={() => setStep("modes")}
          onConfirm={confirmStarter}
        />
      ) : (
        <ReferralStepScreen
          selected={referral}
          detail={referralDetail}
          isSaving={onboarding.isSavingReferral || onboarding.isClaimingStarterDeck}
          onSelect={setReferral}
          onDetailChange={setReferralDetail}
          onBack={!hasStarterClaim ? () => setStep("starter") : undefined}
          onSkip={() => void finishOnboarding(true)}
          onFinish={() => void finishOnboarding(false)}
        />
      )}
    </OnboardingStageShell>
  );
}
