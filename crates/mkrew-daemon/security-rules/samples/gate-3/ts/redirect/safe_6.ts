import { redirect } from "next/navigation";
import { NextRequest } from "next/server";

export async function GET(request: NextRequest) {
  const query = request.nextUrl.searchParams.get("q") ?? "";
  if (query.trim().length === 0) {
    redirect("/");
  }
  const params = new URLSearchParams({ q: query, source: "shortcut" });
  redirect(`/search?${params.toString()}`);
}
