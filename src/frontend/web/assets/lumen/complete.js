/** Tab completion for the command line. No DOM. */

/** Whole lines that finish `text`: dot-commands by name, then past commands, newest first. */
export function completions(text, { commands = [], history = [] }) {
  if (!text.trim()) return [];
  const typed = text.toLowerCase();
  const longer = (line) => line.length > text.length && line.toLowerCase().startsWith(typed);
  const dots = text.startsWith(".") ? commands.filter(longer).sort() : [];
  return [...new Set([...dots, ...history.filter(longer).reverse()])];
}

/** Repeated Tabs walk the matches and come back round to what was typed. */
export class Completer {
  constructor() {
    this.lines = [];
    this.at = 0;
  }

  /** The line to show after a Tab (`step` 1) or Shift+Tab (-1) on `text`. */
  next(text, step, sources) {
    // Anything but the line shown last means the player has typed since.
    if (this.lines[this.at] !== text) {
      this.lines = [text, ...completions(text, sources)];
      this.at = 0;
    }
    this.at = (this.at + step + this.lines.length) % this.lines.length;
    return this.lines[this.at];
  }

  reset() {
    this.lines = [];
    this.at = 0;
  }
}
