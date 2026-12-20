const key = "experimental-providers";
export function experimentalEnabled() {
  try {
    return localStorage.getItem(key) === "1";
  } catch {
    return false;
  }
}
export function setExperimental(value: boolean) {
  if (value) localStorage.setItem(key, "1");
  else localStorage.removeItem(key);
}
