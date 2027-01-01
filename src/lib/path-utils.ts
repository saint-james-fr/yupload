/** Path display helpers. Paths come from macOS, Windows or Linux. */

const CHAR_WIDTH_PX = 8;
const MIN_CHARS = 20;

const segmentsOf = (path: string) => path.split(/[\\/]/).filter(Boolean);

export function getFileName(path: string): string {
  return segmentsOf(path).pop() ?? path;
}

/** The whole path when it fits, else its end: "parent/file", then ".../file". */
export function truncatePathByWidth(path: string, containerWidth: number): string {
  const maxChars = Math.max(Math.floor(containerWidth / CHAR_WIDTH_PX), MIN_CHARS);
  if (path.length <= maxChars) return path;

  const separator = path.includes("\\") ? "\\" : "/";
  const [fileName = path, parent] = segmentsOf(path).reverse();
  if (fileName.length > maxChars) return `...${separator}${fileName.slice(0, maxChars - 4)}...`;
  const withParent = `${parent}${separator}${fileName}`;
  return parent && withParent.length <= maxChars ? withParent : `...${separator}${fileName}`;
}
