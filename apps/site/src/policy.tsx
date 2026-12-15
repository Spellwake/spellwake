import { useState } from "react";
import { createRoot } from "react-dom/client";
import { DEFAULT_POLICY_SECTION, PolicyCommitmentDialog, type PolicySection } from "@spellwake/ui/policy";

export function showPolicy(host: HTMLElement, logoSrc: string, onClose: () => void) {
  const root = createRoot(host);
  function Reader() {
    const [section, setSection] = useState<PolicySection>(DEFAULT_POLICY_SECTION);
    return (
      <PolicyCommitmentDialog
        logoSrc={logoSrc}
        section={section}
        onSectionChange={setSection}
        onClose={() => {
          root.unmount();
          onClose();
        }}
      />
    );
  }
  root.render(<Reader />);
}
