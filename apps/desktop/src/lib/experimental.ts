/**
 * The "Experimental connectors" switch, as the screens speak about it. The
 * choice itself lives in the vault and is read and saved through `ipc`; this
 * module only holds the wording and the one rule for the backend's refusal.
 */

/** What Mail, Organizer and the Connector screen say while the switch is off. */
export const EXPERIMENTAL_OFF_HINT = "Turn on Experimental connectors in Vault settings.";

/** The one-line warning beside the switch in the Vault panel. */
export const EXPERIMENTAL_WARNING = "Runs a local browser to read Vklass and Google; may break.";

/** The sentence the backend refuses connector calls with while the switch is off. */
const REFUSAL = "experimental connectors are turned off";

/**
 * A connector error the owner can act on. The refusal is not a failure, so it
 * becomes the line that says where the switch is.
 */
export function readableConnectorError(message: string): string {
  return message.includes(REFUSAL) ? EXPERIMENTAL_OFF_HINT : message;
}
