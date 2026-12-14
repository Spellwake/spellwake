import { createContext } from "react";

// Modal workspaces make the table HUD inert, including its recovery control.
export const DecisionConnection = createContext<"live" | "reconnecting" | "ended">("live");
