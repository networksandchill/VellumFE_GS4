/** Is this a phone? Decides the simple play screen and which text size applies. */

const PHONE_WIDTH = 600;

/**
 * `?device=mobile` (or `desktop`) overrides detection; the desktop's phone
 * preview uses it. Tablets count as desktops: they have room for the windows.
 */
export function detectDevice({ search = "", userAgent = "", mobileHint, coarse = false, shortSide = Infinity }) {
  const asked = new URLSearchParams(search).get("device");
  if (asked === "mobile" || asked === "desktop") return asked;
  if (/iPhone|iPod/.test(userAgent) || (/Android/.test(userAgent) && /Mobile/.test(userAgent))) return "mobile";
  if (mobileHint === true) return "mobile";
  return coarse && shortSide < PHONE_WIDTH ? "mobile" : "desktop";
}

export function thisDevice() {
  return detectDevice({
    search: location.search,
    userAgent: navigator.userAgent,
    mobileHint: navigator.userAgentData?.mobile,
    coarse: matchMedia("(pointer: coarse)").matches,
    shortSide: Math.min(screen.width, screen.height),
  });
}
