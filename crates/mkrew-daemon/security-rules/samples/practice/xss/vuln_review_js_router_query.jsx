import { useRouter } from "next/router";

export default function Search() {
  const router = useRouter();
  const { q } = router.query;
  return <h1 dangerouslySetInnerHTML={{ __html: "Results: " + q }} />;
}
