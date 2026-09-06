/**
 * Minimal Apple XML plist parser, sufficient for an iTunes Library.xml export.
 *
 * Deliberately dependency-free: the iTunes export uses a small, regular
 * subset of plist (dict / array / string / integer / date / true / false /
 * data), and the file is ~25 MB, so a straightforward tokenizer over the
 * whole document is fine.
 */

export type PlistValue =
  | string
  | number
  | boolean
  | Date
  | Uint8Array
  | PlistValue[]
  | { [key: string]: PlistValue };

const ENTITIES: Record<string, string> = {
  "&amp;": "&",
  "&lt;": "<",
  "&gt;": ">",
  "&quot;": '"',
  "&apos;": "'",
};

export function decodeEntities(s: string): string {
  return s.replace(/&(?:amp|lt|gt|quot|apos|#\d+|#x[0-9a-fA-F]+);/g, (m) => {
    if (m in ENTITIES) return ENTITIES[m];
    if (m.startsWith("&#x")) return String.fromCodePoint(parseInt(m.slice(3, -1), 16));
    return String.fromCodePoint(parseInt(m.slice(2, -1), 10));
  });
}

// Tokenizer. Alternatives, in order:
//   1. close tag for a container      </dict>  </array>
//   2. open (or empty) container      <dict>   <array>   <dict/>
//   3. leaf with a text body          <key>..</key> <string>..</string> <integer>..</integer> ...
//   4. bare boolean                   <true/>  <false/>
// Leaf bodies in iTunes exports never contain '<'.
const TOKEN =
  /<\/(dict|array)>|<(dict|array)(\s*\/)?>|<(key|string|integer|real|date|data)>([^<]*)<\/\4>|<(true|false)\s*\/>/g;

export function parsePlist(xml: string): PlistValue {
  TOKEN.lastIndex = 0;
  const stack: Array<{ kind: "dict" | "array"; value: any; pendingKey?: string }> = [];
  let root: PlistValue | undefined;

  const emit = (v: PlistValue) => {
    if (stack.length === 0) {
      root = v;
      return;
    }
    const top = stack[stack.length - 1];
    if (top.kind === "array") {
      top.value.push(v);
    } else {
      if (top.pendingKey === undefined) throw new Error("dict value without key");
      top.value[top.pendingKey] = v;
      top.pendingKey = undefined;
    }
  };

  let m: RegExpExecArray | null;
  while ((m = TOKEN.exec(xml)) !== null) {
    const [, closeTag, openTag, selfClose, leafTag, body, boolTag] = m;
    if (closeTag) {
      const done = stack.pop();
      if (!done || done.kind !== closeTag) throw new Error(`mismatched </${closeTag}> at ${m.index}`);
      emit(done.value);
    } else if (openTag) {
      if (selfClose) emit(openTag === "dict" ? {} : []);
      else stack.push({ kind: openTag as "dict" | "array", value: openTag === "dict" ? {} : [] });
    } else if (leafTag) {
      switch (leafTag) {
        case "key": {
          const top = stack[stack.length - 1];
          if (!top || top.kind !== "dict") throw new Error(`<key> outside dict at ${m.index}`);
          top.pendingKey = decodeEntities(body);
          break;
        }
        case "string":
          emit(decodeEntities(body));
          break;
        case "integer":
        case "real":
          emit(Number(body));
          break;
        case "date":
          emit(new Date(body));
          break;
        case "data":
          emit(Uint8Array.from(Buffer.from(body.replace(/\s+/g, ""), "base64")));
          break;
      }
    } else if (boolTag) {
      emit(boolTag === "true");
    }
  }
  if (root === undefined) throw new Error("empty plist");
  return root;
}
