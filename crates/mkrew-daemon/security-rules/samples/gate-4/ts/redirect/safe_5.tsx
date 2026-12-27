import { redirect } from "next/navigation";
import { prisma } from "@/lib/prisma";

export default async function ShortLinkPage({ params }: { params: Promise<{ code: string }> }) {
  const { code } = await params;
  const link = await prisma.systemLink.findUnique({ where: { code } });

  if (!link) {
    redirect(`/links/missing?code=${encodeURIComponent(code)}`);
  }
  redirect(`/articles/${link.articleId}`);
}
