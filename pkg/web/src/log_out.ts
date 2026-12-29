import { mutationAuthSessionDelete } from "@/api_client/@tanstack/react-query.gen";
import { setToken } from "@/auth";
import { useMutation } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";

export function useLogOut() {
  const navigate = useNavigate();
  return useMutation({
    ...mutationAuthSessionDelete(),
    onSettled: async () => {
      await navigate({ to: "/library" }); // The next login, maybe somebody else's, doesn't start here
      setToken();
    },
  });
}
