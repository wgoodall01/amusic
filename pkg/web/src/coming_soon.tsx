import { queryGetLibrary } from "@/api_client/@tanstack/react-query.gen";
import {
  Empty,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
} from "@/components/ui/empty";
import { Page } from "@/page";
import type { Icon } from "@phosphor-icons/react";
import { useQuery } from "@tanstack/react-query";
import { useParams } from "@tanstack/react-router";

/** Stands in for a library's page until the API has what it needs. */
export function ComingSoon({
  title,
  icon: Icon,
  text,
}: {
  title: string;
  icon: Icon;
  text: string;
}) {
  const { library } = useParams({ from: "/_app/lib_{$library}" });
  const info = useQuery(queryGetLibrary({ path: { library_id: `lib_${library}` } }));
  return (
    <Page title={title} within={info.data?.library?.name}>
      <Empty className="border">
        <EmptyHeader>
          <EmptyMedia variant="icon">
            <Icon />
          </EmptyMedia>
          <EmptyTitle>Not built yet</EmptyTitle>
          <EmptyDescription>{text}</EmptyDescription>
        </EmptyHeader>
      </Empty>
    </Page>
  );
}
