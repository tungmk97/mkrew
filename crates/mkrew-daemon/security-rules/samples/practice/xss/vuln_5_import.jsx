import { useRouter } from "next/router";
export function Banner() {
  const router = useRouter();
  const html = `<i>${router.query.text}</i>`;
  return <p className="banner" dangerouslySetInnerHTML={{ __html: html }} />;
}
