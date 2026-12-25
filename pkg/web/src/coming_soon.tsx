import { Empty, EmptyHeader, EmptyMedia, EmptyTitle } from "@/components/ui/empty";
import { useLibrary } from "@/music";
import { Page } from "@/page";
import type { Icon } from "@phosphor-icons/react";

/** Stands in for a library's page until the API has what it needs. */
export function ComingSoon({ title, icon: Icon }: { title: string; icon: Icon }) {
  const { name } = useLibrary();
  return (
    <Page title={title} within={name}>
      <Empty className="border">
        <EmptyHeader>
          <EmptyMedia variant="icon">
            <Icon />
          </EmptyMedia>
          <EmptyTitle>Not built yet</EmptyTitle>
        </EmptyHeader>
      </Empty>
    </Page>
  );
}
