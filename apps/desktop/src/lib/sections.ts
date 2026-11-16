/**
 * The ribbon's sections. The Connector section is a developer's tool, so it
 * only exists while the Experimental connectors switch is on; everything else
 * is always offered.
 */
export type Section =
  | "life"
  | "projects"
  | "collections"
  | "keys"
  | "documents"
  | "organizer"
  | "mail"
  | "connector";

const EXPERIMENTAL_SECTIONS: readonly Section[] = ["connector"];

/** Whether the ribbon and the command palette should offer `section` now. */
export function sectionVisible(section: Section, experimentalConnectors: boolean): boolean {
  return experimentalConnectors || !EXPERIMENTAL_SECTIONS.includes(section);
}
