// A pasta de contorno do app, com o símbolo colorido do seu tipo (ver lib/folderIcons).
import { folderIconFor } from "../lib/folderIcons";
import { Icon } from "./Icons";

export function FolderIcon({ name, open, size = 15, className }: { name: string; open: boolean; size?: number; className?: string }) {
  const def = folderIconFor(name);
  const folder = open ? "folderOpen" : "folder";
  if (!def.glyph) return <Icon name={folder} size={size} className={`${className ?? ""} folder-icon`} />;
  const glyph = { d: def.glyph, strokeLinecap: "round", strokeLinejoin: "round" } as const;
  return (
    <Icon name={folder} size={size} className={`${className ?? ""} folder-icon`}>
      {/* Selo no canto: o halo na cor do fundo separa o símbolo do contorno da pasta. */}
      <g transform="translate(10 10) scale(0.6)">
        <path {...glyph} fill="var(--bg)" stroke="var(--bg)" strokeWidth={8} />
        <path {...glyph} fill={def.solid ? def.color : "none"} stroke={def.solid ? "none" : def.color} strokeWidth={2.8} />
      </g>
    </Icon>
  );
}
