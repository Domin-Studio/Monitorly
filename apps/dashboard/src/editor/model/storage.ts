import { linkProblem } from "./links";
import type { Background, Block, BoxStyle, Layout } from "./types";

const link = (url: string): string => (linkProblem(url) === null ? url.trim() : "");
const asset = (url: string): string => (/^\/assets\/[\w./-]+$/.test(url) ? url : "");
const complete = <T extends { url: string }>(links: T[]): T[] =>
  links.filter((l) => link(l.url) !== "").map((l) => ({ ...l, url: link(l.url) }));

const background = (b: Background): Background =>
  b.kind === "image" && !asset(b.url) ? { kind: "none" } : b;
const style = (s: BoxStyle): BoxStyle => ({ ...s, background: background(s.background) });

function props(block: Block): Block {
  switch (block.type) {
    case "header":
      return { ...block, props: { ...block.props, links: complete(block.props.links) } };
    case "footer":
      return { ...block, props: { ...block.props, links: complete(block.props.links) } };
    case "social_links":
      return { ...block, props: { links: complete(block.props.links) } };
    case "image":
      return {
        ...block,
        props: { ...block.props, url: asset(block.props.url), link: link(block.props.link) },
      };
    case "button":
      return { ...block, props: { ...block.props, url: link(block.props.url) } };
    case "contact": {
      const { email, phone, url } = block.props;
      return {
        ...block,
        props: {
          ...block.props,
          url: link(url),
          email: /^[^\s@\\]+@[^\s@\\]+$/.test(email) ? email : "",
          phone: /^[\d +()\-./]*$/.test(phone) ? phone : "",
        },
      };
    }
    default:
      return block;
  }
}

/**
 * The layout as it is saved. The server refuses links and addresses that are only half typed, and a
 * draft must not stop saving because of one, so unfinished entries are left out until they are valid.
 */
export const forStorage = (layout: Layout): Layout => ({
  ...layout,
  theme: { ...layout.theme, background: background(layout.theme.background) },
  sections: layout.sections.map((s) => ({
    ...s,
    style: style(s.style),
    columns: s.columns.map((c) => ({
      ...c,
      blocks: c.blocks.map((b) => ({ ...props(b), style: style(b.style) })),
    })),
  })),
});
