export interface AnsiSegment {
  text: string;
  className: string;
}

const FG_COLORS: Record<number, string> = {
  30: 'text-zinc-500',
  31: 'text-red-400',
  32: 'text-emerald-400',
  33: 'text-amber-300',
  34: 'text-sky-400',
  35: 'text-fuchsia-400',
  36: 'text-cyan-300',
  37: 'text-zinc-200',
  90: 'text-zinc-400',
  91: 'text-red-300',
  92: 'text-emerald-300',
  93: 'text-yellow-200',
  94: 'text-sky-300',
  95: 'text-fuchsia-300',
  96: 'text-cyan-200',
  97: 'text-white',
};

// Parses ANSI SGR codes safely into text spans without HTML injection.
export function parseAnsiLine(line: string): AnsiSegment[] {
  const escRegex = /\x1b\[([0-9;]*)m/g;
  const segments: AnsiSegment[] = [];
  let lastIndex = 0;
  let currentColor = defaultLineColor(line);
  let bold = false;

  let match: RegExpExecArray | null;
  while ((match = escRegex.exec(line)) !== null) {
    if (match.index > lastIndex) {
      segments.push({
        text: line.slice(lastIndex, match.index),
        className: `${currentColor} ${bold ? 'font-semibold' : ''}`.trim(),
      });
    }

    const codes = match[1]
      .split(';')
      .filter(Boolean)
      .map((n) => Number.parseInt(n, 10));

    if (codes.length === 0 || codes.includes(0)) {
      currentColor = defaultLineColor(line);
      bold = false;
    } else {
      for (const code of codes) {
        if (code === 1) bold = true;
        if (code === 22) bold = false;
        if (FG_COLORS[code]) currentColor = FG_COLORS[code];
      }
    }

    lastIndex = escRegex.lastIndex;
  }

  if (lastIndex < line.length) {
    segments.push({
      text: line.slice(lastIndex),
      className: `${currentColor} ${bold ? 'font-semibold' : ''}`.trim(),
    });
  }

  return segments.length > 0 ? segments : [{ text: line, className: currentColor }];
}

function defaultLineColor(line: string): string {
  if (line.includes('/ERROR') || line.includes('FATAL') || line.includes('Exception')) {
    return 'text-red-400';
  }
  if (line.includes('/WARN')) {
    return 'text-amber-300';
  }
  if (line.includes('Done (') && line.includes('For help, type')) {
    return 'text-emerald-400';
  }
  return 'text-zinc-200';
}

export function lineLogLevel(line: string): 'error' | 'warn' | 'info' {
  if (line.includes('/ERROR') || line.includes('FATAL') || line.includes('Exception')) {
    return 'error';
  }
  if (line.includes('/WARN')) {
    return 'warn';
  }
  return 'info';
}
