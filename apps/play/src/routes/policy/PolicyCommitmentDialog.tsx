import type { ComponentProps, ReactElement } from "react";
import { Link, useNavigate } from "react-router-dom";
import { ArrowLeft } from "@spellwake/ui/icons";
import {
  PolicyCommitmentDialog as SharedPolicyDialog,
  PolicyReader,
  SECTION_LABEL,
  type PolicySection,
} from "@spellwake/ui/policy";
import * as s from "./policy.css";

export { POLICY_SECTIONS, type PolicySection } from "@spellwake/ui/policy";

const logoSrc = `${import.meta.env.BASE_URL}logo.svg`;
const SECTION_PATH: Record<PolicySection, string> = {
  agreement: "/agreement",
  privacy: "/privacy",
  terms: "/terms",
};

export function PolicyCommitmentDialog(
  props: Omit<ComponentProps<typeof SharedPolicyDialog>, "logoSrc">,
): ReactElement {
  return <SharedPolicyDialog {...props} logoSrc={logoSrc} />;
}

/**
 * Public standalone Policy & Terms route (`/agreement`, `/privacy`, `/terms`, `/policy`).
 * Shares the exact same single-source policy content as `PolicyCommitmentDialog`.
 */
export function PolicyPage({
  section,
}: {
  section: PolicySection;
}): ReactElement {
  const navigate = useNavigate();
  return (
    <section className={s.pageScene} aria-label={SECTION_LABEL[section]}>
      <div className={s.pageFrame}>
        <div className={s.pageTopBar}>
          <Link to="/" className={s.pageBackLink}>
            <ArrowLeft size={15} aria-hidden="true" />
            <span>Return to Spellwake</span>
          </Link>
        </div>
        <div className={s.pageShell}>
          <PolicyReader
            logoSrc={logoSrc}
            section={section}
            onSectionChange={(next) => {
              void navigate(SECTION_PATH[next]);
            }}
          />
        </div>
      </div>
    </section>
  );
}
