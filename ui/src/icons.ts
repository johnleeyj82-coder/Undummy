const files = import.meta.glob<string>(
  "/node_modules/@phosphor-icons/core/assets/regular/{house-simple,package,desktop-tower,check-circle,warning-circle,lock-simple,cloud,copy,folder-open,arrow-left,cpu,graphics-card,memory,hard-drive,circuitry,monitor,windows-logo,clock-countdown,browser,app-window,bug,cube,browsers,brain,film-strip,moon,hard-drives,device-mobile,puzzle-piece,file-text,trash,download-simple,calendar-blank,arrows-out,circle,spinner-gap,minus-circle,pulse,magnifying-glass,clock-counter-clockwise,x,arrow-counter-clockwise,power,thermometer-simple,file,file-pdf,file-doc,file-xls,file-ppt,file-zip,image,music-notes,gear-six,plus,game-controller}.svg",
  { query: "?raw", import: "default", eager: true },
);
const byName = Object.fromEntries(Object.entries(files).map(([p, svg]) => [p.split("/").pop()!.slice(0, -4), svg]));

export class Html { constructor(readonly s: string) {} toString() { return this.s; } }

export function icon(name: string, size = 24): Html {
  return new Html((byName[name] ?? "").replace("<svg", `<svg aria-hidden="true" class="i" width="${size}" height="${size}"`));
}
