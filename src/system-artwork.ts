const artwork = new Map<string, string>();

// The first name is the system ID. Other names are display-only artwork aliases.
const logos: [string, ...string[]][] = [
  ['arcade', 'mame', 'mamelibretro', 'fba', 'fbneo'],
  ['atari2600', 'a2600'],
  ['atari800', 'atari8bit'],
  ['dreamcast', 'dc', 'segadreamcast'],
  ['gg', 'gamegear', 'segagamegear'],
  ['gb', 'gameboy'],
  ['gba', 'gameboyadvance'],
  ['gbc', 'gameboycolor'],
  ['gamecube', 'gc', 'ngc', 'nintendogamecube'],
  ['nes', 'fc', 'famicom'],
  ['n64', 'nintendo64'],
  ['nds', 'ds', 'nintendods'],
  ['3ds', 'n3ds', 'nintendo3ds'],
  ['switch', 'nintendoswitch'],
  ['wii', 'nintendowii'],
  ['snes', 'sfc', 'supernintendo', 'superfamicom'],
  ['megadrive', 'md', 'genesis', 'segagenesis', 'segamegadrive'],
  ['pce', 'pcengine', 'turbografx16', 'pcecd'],
  ['saturn', 'segasaturn'],
  ['sega32x', '32x'],
  ['segacd', 'megacd', 'mdcd'],
  ['sms', 'mastersystem', 'segamastersystem'],
  ['psx', 'ps', 'ps1', 'playstation', 'sonyplaystation'],
  ['ps2', 'playstation2', 'sonyplaystation2'],
  ['psp', 'playstationportable', 'sonypsp'],
  ['psvita', 'playstationvita', 'vita', 'sonypsvita'],
  ['xbox', 'microsoftxbox', 'originalxbox'],
  ['xbox360', 'microsoftxbox360']
];

for (const [id, ...aliases] of logos) {
  for (const name of [id, ...aliases]) artwork.set(name, `assets/system-logos/${id}.png`);
}

export function systemArtwork(system: string): string | undefined {
  return artwork.get(system.toLowerCase().replace(/[^a-z0-9]/g, ''));
}
