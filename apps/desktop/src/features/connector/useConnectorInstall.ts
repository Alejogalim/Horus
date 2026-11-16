/**
 * One connector install at a time, as the Connector screen shows it.
 *
 * The backend answers `connector_install` as soon as the work starts, so the
 * step list and the log come from events. A done event asks the caller to
 * re-run the requirements probe.
 */
import { useCallback, useEffect, useRef, useState } from "react";
import {
  IpcCallError,
  ipc,
  onConnectorInstallDone,
  onConnectorInstallProgress,
} from "../../lib/ipc";
import { readableConnectorError } from "../../lib/experimental";

export interface ConnectorInstallLine {
  step: string;
  line: string;
}

export interface ConnectorInstallState {
  /** The step that is running, or the one that failed. */
  step: string;
  /** Every step that has started, in order. */
  steps: string[];
  lines: ConnectorInstallLine[];
  done: boolean;
  error: string | null;
}

function emptyState(): ConnectorInstallState {
  return { step: "", steps: [], lines: [], done: false, error: null };
}

function readableError(error: unknown): string {
  if (error instanceof IpcCallError) return readableConnectorError(error.message);
  return "The connector could not be installed.";
}

export function useConnectorInstall(onSettled: (name: string) => void) {
  const [installs, setInstalls] = useState<Record<string, ConnectorInstallState>>({});
  const settled = useRef(onSettled);

  useEffect(() => {
    settled.current = onSettled;
  }, [onSettled]);

  useEffect(() => {
    const stopProgress = onConnectorInstallProgress((event) => {
      setInstalls((current) => {
        const previous = current[event.name] ?? emptyState();
        const steps = previous.steps.includes(event.step)
          ? previous.steps
          : [...previous.steps, event.step];
        const lines =
          event.line === null
            ? previous.lines
            : [...previous.lines, { step: event.step, line: event.line }];
        return { ...current, [event.name]: { ...previous, step: event.step, steps, lines } };
      });
    });
    const stopDone = onConnectorInstallDone((event) => {
      setInstalls((current) => {
        const previous = current[event.name] ?? emptyState();
        return {
          ...current,
          [event.name]: { ...previous, done: true, error: event.error },
        };
      });
      settled.current(event.name);
    });
    return () => {
      stopProgress();
      stopDone();
    };
  }, []);

  const install = useCallback(async (name: string) => {
    setInstalls((current) => ({ ...current, [name]: emptyState() }));
    try {
      await ipc.connectorInstall(name);
    } catch (caught) {
      setInstalls((current) => ({
        ...current,
        [name]: {
          ...(current[name] ?? emptyState()),
          done: true,
          error: readableError(caught),
        },
      }));
    }
  }, []);

  const remove = useCallback(async (name: string) => {
    try {
      await ipc.connectorInstallRemove(name);
      settled.current(name);
    } catch (caught) {
      setInstalls((current) => ({
        ...current,
        [name]: {
          ...(current[name] ?? emptyState()),
          done: true,
          error: readableError(caught),
        },
      }));
    }
  }, []);

  return { installs, install, remove };
}
