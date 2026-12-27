import { readFile } from "node:fs/promises";
import { NextRequest, NextResponse } from "next/server";

const cache = new Map<string, string>();

const LOCALE_FILES = new Map<string, string>([
  ["en", "locales/en.json"],
  ["vi", "locales/vi.json"],
  ["ja", "locales/ja.json"],
]);

export async function GET(request: NextRequest) {
  const locale = request.nextUrl.searchParams.get("locale") ?? "en";
  const file = LOCALE_FILES.get(locale);
  if (!file) {
    return NextResponse.json({ error: "unknown locale" }, { status: 404 });
  }
  let messages = cache.get(locale);
  if (!messages) {
    messages = await readFile(file, "utf8");
    cache.set(locale, messages);
  }
  return NextResponse.json(JSON.parse(messages));
}
