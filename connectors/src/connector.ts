/**
 * Helper for connectors written in TypeScript: you supply the four functions,
 * it registers them as MCP tools with the contract's schemas and serves them
 * over stdio. Answers are validated against the contract before they leave.
 */
import { McpServer } from "@modelcontextprotocol/server";
import { serveStdio } from "@modelcontextprotocol/server/stdio";
import type * as z from "zod";
import { tools, type ToolName } from "./contract.ts";

type In<T extends ToolName> = z.infer<(typeof tools)[T]["input"]>;
type Out<T extends ToolName> = z.infer<(typeof tools)[T]["output"]>;
type Handler<T extends ToolName> = (input: In<T>) => Out<T> | Promise<Out<T>>;

export type ConnectorHandlers = {
  [T in Exclude<ToolName, "list_notifications" | "list_messages" | "list_courses">]: Handler<T>;
} & {
  list_notifications?: Handler<"list_notifications">;
  list_messages?: Handler<"list_messages">;
  list_courses?: Handler<"list_courses">;
};

export function serveConnector(handlers: ConnectorHandlers): void {
  void serveStdio(() => {
    const server = new McpServer({ name: "horus-connector", version: "1.0.0" });
    // One loop registers tools of five different shapes, which registerTool's
    // per-tool generics cannot follow. ConnectorHandlers already ties each
    // handler to its schemas, so the loop itself is typed loosely.
    const register = server.registerTool.bind(server) as unknown as (
      name: string,
      config: { description: string; inputSchema: unknown; outputSchema: unknown },
      run: (input: unknown) => Promise<unknown>,
    ) => void;
    for (const name of Object.keys(tools) as ToolName[]) {
      const handler = handlers[name] as Handler<ToolName> | undefined;
      if (!handler) continue;
      register(
        name,
        { description: tools[name].description, inputSchema: tools[name].input, outputSchema: tools[name].output },
        async (input: unknown) => {
          const output = await handler(input as never);
          return { content: [{ type: "text", text: JSON.stringify(output) }], structuredContent: output };
        },
      );
    }
    return server;
  });
}
