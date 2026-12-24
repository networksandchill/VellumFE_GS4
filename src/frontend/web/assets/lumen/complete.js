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

  /** The rest of the line Tab would show, when that line begins with `text`. */
  hint(text, sources) {
    const cycling = this.lines.length > 0 && this.lines[this.at] === text;
    const line = cycling ? this.lines[(this.at + 1) % this.lines.length] : completions(text, sources)[0];
    const longer = line && line.length > text.length && line.toLowerCase().startsWith(text.toLowerCase());
    return longer ? line.slice(text.length) : "";
  }

  reset() {
    this.lines = [];
    this.at = 0;
  }
}
