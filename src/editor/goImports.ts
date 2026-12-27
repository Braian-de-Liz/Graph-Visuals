// Imports de Go: o caminho aponta para um pacote (diretório), não para um
// arquivo. O diretório sai do `module` do go.mod (ou de `vendor/`).
import { syntaxTree } from "@codemirror/language";
import type { EditorState } from "@codemirror/state";
import { dirName } from "../lib/paths";

export const isGoFile = (path: string | null) => !!path && /\.go$/i.test(path);

/** Leitura do projeto; caminhos relativos com `/`. Rejeita se não existir. */
export interface GoFs {
  read: (rel: string) => Promise<string>;
  /** Nomes dos arquivos (sem pastas) de um diretório. */
  listFiles: (relDir: string) => Promise<string[]>;
}

/** Caminho de importação na posição `pos` (sem as aspas), se houver. */
export function goImportAt(state: EditorState, pos: number): { from: number; to: number; spec: string } | null {
  for (const side of [1, -1] as const) {
    const node = syntaxTree(state).resolveInner(pos, side);
    if (node.name !== "String" || node.parent?.name !== "ImportSpec") continue;
    const from = node.from + 1;
    const to = node.to - 1;
    if (to > from) return { from, to, spec: state.sliceDoc(from, to) };
  }
  return null;
}

/** Nome declarado em `module ...` no go.mod. */
export function goModuleName(goMod: string): string | null {
  const m = /^\s*module\s+(?:"([^"]+)"|`([^`]+)`|([^\s"`(]+))/m.exec(goMod);
  return m ? (m[1] ?? m[2] ?? m[3]) : null;
}

/** Arquivo que melhor representa o pacote: `<pacote>.go`, `doc.go` ou o primeiro que não é teste. */
export function goPackageFile(names: string[], spec: string): string | null {
  const go = names.filter((n) => /\.go$/i.test(n) && !/_test\.go$/i.test(n)).sort();
  // Em `exemplo.com/lib/v2`, o pacote costuma se chamar `lib`.
  const pkg = spec.replace(/\/v\d+$/, "").split("/").pop();
  return go.find((n) => n === `${pkg}.go`) ?? go.find((n) => n === "doc.go") ?? go[0] ?? null;
}

const join = (dir: string, rest: string) => (dir && rest ? `${dir}/${rest}` : dir || rest);

/**
 * Arquivo do pacote `spec` importado por `fileRel`, ou null (biblioteca padrão
 * ou módulo externo). `goMods` são os go.mod conhecidos do projeto; os das
 * pastas acima do arquivo são sempre testados.
 */
export async function resolveGoImport(spec: string, fileRel: string, goMods: string[], fs: GoFs): Promise<string | null> {
  const ancestors: string[] = [];
  for (let d = dirName(fileRel); ; d = dirName(d)) {
    ancestors.push(d);
    if (!d) break;
  }
  const modDirs = [...new Set([...ancestors, ...goMods.map(dirName)])];
  const mods = await Promise.all(
    modDirs.map(async (dir) => ({ dir, name: goModuleName(await fs.read(join(dir, "go.mod")).catch(() => "")) })),
  );
  const dirs = mods
    .filter((m): m is { dir: string; name: string } => !!m.name && (spec === m.name || spec.startsWith(m.name + "/")))
    // O módulo mais específico vence; no empate, o mais próximo do arquivo.
    .sort((a, b) => b.name.length - a.name.length)
    .map((m) => join(m.dir, spec.slice(m.name.length + 1)));
  dirs.push(...ancestors.map((d) => join(join(d, "vendor"), spec)));

  for (const dir of dirs) {
    const file = goPackageFile(await fs.listFiles(dir).catch(() => []), spec);
    if (file) return join(dir, file);
  }
  return null;
}
