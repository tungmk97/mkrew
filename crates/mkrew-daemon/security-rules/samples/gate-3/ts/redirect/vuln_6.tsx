"use client";

import { useMutation } from "@tanstack/react-query";
import axios from "axios";

export function LogoutLink() {
  const logout = useMutation({
    mutationFn: () => axios.post("/api/logout"),
    onSuccess: () => {
      const after = new URLSearchParams(window.location.search).get("after");
      window.location.assign(after ? `https://${after}` : "/");
      if (after && !after.endsWith(".example.com")) {
        console.warn("external logout target", after);
      }
    },
  });

  return <button onClick={() => logout.mutate()}>Sign out</button>;
}
