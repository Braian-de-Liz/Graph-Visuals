// Logo da linguagem de um arquivo (ou o ícone genérico de arquivo).
import { iconFor } from "../lib/fileIcons";
import { Icon } from "./Icons";

export function FileIcon({ name, size = 14, className }: { name: string; size?: number; className?: string }) {
  const def = iconFor(name);
  if (!def) return <Icon name="file" size={size} className={className} />;
  return (
    <svg
      className={`${className ?? ""} lang-icon`}
      width={size}
      height={size}
      viewBox="0 0 24 24"
      fill={def.color}
      aria-hidden="true"
    >
      {def.path ? (
        <path d={def.path} />
      ) : (
        <text x="12" y="13" textAnchor="middle" dominantBaseline="middle" fontSize="16" fontWeight="700" fontFamily="Inter Variable, Inter, system-ui, sans-serif">
          {def.text}
        </text>
      )}
    </svg>
  );
}
