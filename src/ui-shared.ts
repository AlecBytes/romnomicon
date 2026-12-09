/**
 * A rejection as text for the page. Native commands reject with plain strings;
 * a thrown `Error` contributes only its message, never an "Error: " prefix.
 */
export function errorMessage(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}
