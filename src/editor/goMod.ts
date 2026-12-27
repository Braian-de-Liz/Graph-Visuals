// Realce de go.mod e go.work (o CodeMirror não tem um pacote para eles).
import { StreamLanguage } from "@codemirror/language";

export const goModLanguage = StreamLanguage.define<null>({
  name: "go.mod",
  languageData: { commentTokens: { line: "//" } },
  token(stream) {
    if (stream.eatSpace()) return null;
    if (stream.match("//")) {
      stream.skipToEnd();
      return "comment";
    }
    if (stream.match(/^"[^"]*"?/) || stream.match(/^`[^`]*`?/)) return "string";
    if (stream.match("=>")) return "operator";
    if (stream.match(/^[()[\],]/)) return "punctuation";
    const first = !stream.string.slice(0, stream.pos).trim();
    if (first && stream.match(/^(module|go|toolchain|godebug|require|replace|exclude|retract|tool|ignore|use)(?=[\s(]|$)/)) return "keyword";
    if (stream.match(/^v?\d+\.\d[\w.+-]*/)) return "number";
    stream.match(/^(?:(?!\/\/|=>)[^\s()[\],"`])+/) || stream.next();
    return "string";
  },
});
