import { loadPdf } from "./pdf";

export interface AiProvider {
  id: string;
  name: string;
  needsKey: boolean;
  keyHint?: string;
}

export const PROVIDERS: AiProvider[] = [
  {
    id: "gemini",
    name: "Google Gemini",
    needsKey: true,
    keyHint: "get one at aistudio.google.com/apikey",
  },
  {
    id: "anthropic",
    name: "Anthropic Claude",
    needsKey: true,
    keyHint: "get one at console.anthropic.com/settings/keys",
  },
  {
    id: "openai",
    name: "OpenAI",
    needsKey: true,
    keyHint: "get one at platform.openai.com/api-keys",
  },
  {
    id: "openrouter",
    name: "OpenRouter (all models, one key)",
    needsKey: true,
    keyHint: "get one at openrouter.ai/keys",
  },
];

export function getProvider(id: string): AiProvider {
  return PROVIDERS.find((p) => p.id === id) ?? PROVIDERS[0];
}

const IS_WINDOWS =
  typeof navigator !== "undefined" &&
  navigator.platform.toLowerCase().includes("win");

export const CLI_PRESETS: Record<string, string> = {
  opencode: IS_WINDOWS
    ? "opencode run --format json"
    : 'opencode run "$(cat)" --format json',
  claude: IS_WINDOWS ? "claude -p" : 'claude -p "$(cat)"',
};

export function defaultCliCommand(): string {
  return CLI_PRESETS.opencode;
}

export function detectCliTool(command: string): string {
  const cmd = command.trim();
  if (cmd.startsWith("opencode")) return "opencode";
  if (cmd.startsWith("claude")) return "claude";
  return "custom";
}

const STUDY_GUIDE =
  "You are a helpful AI study assistant for a medical student. Answer clearly, accurately, and concisely.";

/** Build the prompt sent to a CLI agent on stdin. */
export function buildCliPrompt(
  messages: { role: "user" | "assistant"; content: string }[],
  context: string[],
  resumingSession: boolean,
): string {
  const parts: string[] = [];
  if (context.length) {
    parts.push(
      `${STUDY_GUIDE}\n\nUser-provided study material (their saved notes and/or PDF excerpts):\n${context.join("\n\n---\n\n")}\n\nUse it whenever relevant to answer questions.`,
    );
  }
  // With an active CLI session, the agent already has the earlier turns;
  // sending them again would duplicate the conversation.
  const turns = resumingSession ? messages.slice(-1) : messages;
  for (const m of turns) {
    parts.push(`${m.role === "assistant" ? "Assistant" : "User"}: ${m.content}`);
  }
  parts.push("Assistant:");
  return parts.join("\n\n");
}

const EXTRACT_MAX = 22_000;

export async function extractPdfText(
  data: Uint8Array,
  maxChars = EXTRACT_MAX,
): Promise<string> {
  const doc = await loadPdf(data);
  const pages: string[] = [];
  let totalLen = 0;
  const limit = Math.min(doc.numPages, 40);
  for (let i = 1; i <= limit && totalLen < maxChars; i++) {
    const page = await doc.getPage(i);
    const content = await page.getTextContent();
    const text = content.items
      .map((it: any) => ("str" in it ? it.str : ""))
      .join(" ")
      .trim();
    if (!text) continue;
    const chunk = `[Page ${i}]\n${text}`;
    totalLen += chunk.length;
    pages.push(chunk);
  }
  await doc.loadingTask.destroy();
  const joined = pages.join("\n\n");
  if (joined.length > maxChars) return joined.slice(0, maxChars) + "\n\n[truncated]";
  return joined || "(no extractable text)";
}
