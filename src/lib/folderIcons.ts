// Ícones de pasta por nome na árvore de arquivos: uma cor e um símbolo por tipo.
import { siDocker, siGit, siGithub, siRust } from "simple-icons";

export interface FolderDef {
  color: string;
  /** Path SVG em viewBox 24x24, desenhado como selo no canto da pasta. */
  glyph?: string;
  /** Logos são preenchidos; os demais símbolos são traços. */
  solid?: boolean;
  names: string[];
}

export const DEFAULT_FOLDER: FolderDef = { color: "", names: [] };

const FOLDERS: FolderDef[] = [
  { color: "#4FB477", glyph: "M9 6l-6 6 6 6M15 6l6 6-6 6", names: ["src", "source", "app", "apps"] },
  { color: "#4C9CE0", glyph: "M4 4h6v6H4zM14 4h6v6h-6zM4 14h6v6H4zM14 14h6v6h-6z", names: ["components", "component", "ui", "widgets"] },
  { color: "#9B7BFF", glyph: "M4 5h16v14H4zM4 10h16M9 10v9", names: ["pages", "views", "screens", "layouts", "routes"] },
  { color: "#2BB3B3", glyph: "M5 8l7-4 7 4v8l-7 4-7-4zM5 8l7 4 7-4M12 12v8", names: ["lib", "libs", "packages", "modules", "core", "shared"] },
  { color: "#D9A441", glyph: "M14 4a6 6 0 0 0-5 8l-6 6 3 3 6-6a6 6 0 0 0 8-7l-4 3-3-3 3-4z", names: ["utils", "util", "helpers", "tools", "scripts", "bin"] },
  { color: "#E57BA6", glyph: "M12 3a9 9 0 1 0 0 18c3 0 1-4 4-4h5c1-8-3-14-9-14zM7 11h.5M10 7h.5M15 7h.5", names: ["styles", "style", "css", "scss", "themes", "theme", "design"] },
  { color: "#C26BF0", glyph: "M4 5h16v14H4zM4 17l5-5 4 4 3-3 4 4M15 9h.5", names: ["assets", "images", "img", "icons", "media", "public", "static", "fonts"] },
  { color: "#5B9BE8", glyph: "M5 4h9l5 5v11H5zM8 12h8M8 16h8", names: ["docs", "doc", "documentation", "spec", "specs"] },
  { color: "#6FCB5B", glyph: "M9 3h6M10 3v6l-5 10c0 1 1 2 2 2h10c1 0 2-1 2-2L14 9V3M7.5 15h9", names: ["test", "tests", "__tests__", "e2e", "__mocks__", "fixtures"] },
  { color: "#E8A27C", glyph: "M4 7h16M4 12h16M4 17h16M9 5v4M15 10v4M8 15v4", names: ["config", "configs", "settings", ".config", ".vscode", ".idea", ".cargo"] },
  { color: "#E5C453", glyph: "M7 8a5 3 0 1 0 10 0 5 3 0 1 0-10 0M7 8v9c0 4 10 4 10 0V8", names: ["data", "db", "database", "migrations", "prisma", "store", "stores", "state"] },
  { color: "#40C4FF", glyph: "M7 7h10v10H7zM12 3v4M12 17v4M3 12h4M17 12h4", names: ["api", "server", "services", "backend"] },
  { color: "#7FD1AE", glyph: "M9 4c-5 0-1 7-5 8 4 1 0 8 5 8M15 4c5 0 1 7 5 8-4 1 0 8-5 8", names: ["hooks", "types", "typings", "interfaces", "models"] },
  { color: "#FF8A5C", glyph: "M12 3l2 6 6 3-6 3-2 6-2-6-6-3 6-3z", names: [".claude", ".agents", ".codex", ".cursor", ".gemini", ".kiro", "agents", "skills"] },
  { color: "#6E7681", glyph: "M4 7l8-4 8 4v10l-8 4-8-4zM4 7l8 4 8-4M12 11v10", names: ["node_modules", "vendor", "dist", "build", "out", "target", ".next", "coverage", ".cache"] },
  { color: "#E8835C", glyph: siRust.path, solid: true, names: ["src-tauri", "rust", "crates"] },
  { color: "#F2603F", glyph: siGit.path, solid: true, names: [".git"] },
  { color: "#AAB4C0", glyph: siGithub.path, solid: true, names: [".github"] },
  { color: "#4C8DFF", glyph: siDocker.path, solid: true, names: ["docker", ".docker", ".devcontainer"] },
];

const BY_NAME = new Map(FOLDERS.flatMap((def) => def.names.map((n) => [n, def] as const)));

/** Definição do ícone de uma pasta (a genérica se o nome não for conhecido). */
export function folderIconFor(name: string): FolderDef {
  return BY_NAME.get(name.toLowerCase()) ?? DEFAULT_FOLDER;
}
