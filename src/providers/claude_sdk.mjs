// One SDK query per host request. Rust owns deadlines, admission and process-group cleanup.
import { execFileSync, spawn } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const sdkVersion = "0.3.293";
const maxLineBytes = 1024 * 1024;

async function emit(message) {
  const line = JSON.stringify(message) + "\n";
  if (Buffer.byteLength(line) > maxLineBytes) throw new Error("SDK message too large");
  await new Promise((resolve, reject) => {
    process.stdout.write(line, (error) => error ? reject(error) : resolve());
  });
}

let stage = "setup";
try {
  // Resolve only the global installation, never code supplied by the workspace.
  const root = execFileSync("npm", ["root", "--global"], {
    encoding: "utf8", timeout: 10_000, maxBuffer: 4096, stdio: ["ignore", "pipe", "ignore"],
  }).trim();
  const directory = join(root, "@anthropic-ai", "claude-agent-sdk");
  if (JSON.parse(readFileSync(join(directory, "package.json"), "utf8")).version !== sdkVersion) {
    throw new Error("Unsupported SDK version");
  }
  const { query } = await import(pathToFileURL(join(directory, "sdk.mjs")).href);
  if (process.argv.at(-1) === "--check") {
    await emit({ version: sdkVersion });
  } else {
    stage = "query";
    const options = JSON.parse(readFileSync(process.argv.at(-1), "utf8"));
    let nativeExit;
    const session = query({
      // The relay substitutes the full, ordered host conversation, including signed thinking.
      // No assistant-input protocol or mutable Claude session files are involved.
      prompt: "Continue the supplied conversation.",
      options: {
        ...options,
        env: process.env,
        // Keep the CLI and its children in Rust's process group, including on parent failure.
        spawnClaudeCodeProcess: ({ command, args, ...settings }) => {
          if (nativeExit) throw new Error("Only one Claude process is allowed per request");
          const child = spawn(command, args, {
            ...settings, detached: false, stdio: ["pipe", "pipe", "pipe"],
          });
          nativeExit = new Promise((resolve) => child.once("close", (code) => resolve(code)));
          return child;
        },
      },
    });
    try {
      for await (const message of session) {
        if (["assistant", "result", "stream_event"].includes(message.type)) await emit(message);
      }
    } finally {
      session.close();
      if (nativeExit) await emit({ type: "sdk_exit", code: await nativeExit });
    }
  }
} catch {
  // Never copy SDK exception text: it can contain credential-bearing URLs or prompts.
  await emit({ type: "sdk_error", stage });
  process.exitCode = 1;
}
