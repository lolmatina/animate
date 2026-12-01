import { projectStore } from "@/shared/lib";
import { Input } from "@/shared/ui";

/** The open project's name, renamed in place (Enter or blur). */
export function ProjectNameField({ id, name }: { id: string; name: string }) {
  return (
    <Input
      key={name}
      aria-label="Project name"
      className="h-7 w-48 border-transparent bg-transparent text-center text-xs shadow-none hover:border-input focus-visible:border-ring dark:bg-transparent"
      defaultValue={name}
      onKeyDown={(e) => {
        if (e.key === "Enter") e.currentTarget.blur();
        if (e.key === "Escape") {
          e.currentTarget.value = name;
          e.currentTarget.blur();
        }
      }}
      onBlur={(e) => {
        const next = e.currentTarget.value.trim();
        if (next && next !== name) void projectStore().rename(id, next);
        else e.currentTarget.value = name;
      }}
    />
  );
}
