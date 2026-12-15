/** Shared by the landing page, play app, install manifest, and social preview. */
export const TAGLINE = "An unofficial open-source digital tabletop for MTG.";
export const DESCRIPTION =
  `${TAGLINE} Play any card in Open Play, or collect, trade, and compete with zero pay-to-win.`;

export function renderProductCopy(html: string): string {
  return html
    .replaceAll("@spellwakeTagline", TAGLINE)
    .replaceAll("@spellwakeDescription", DESCRIPTION);
}
