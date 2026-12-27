// The interface's command map (commands.ts) against the Rust side (commands.rust.ts, written by
// scripts/command-types.mjs). Types only: nothing here reaches a bundle, `pnpm check` is the test.
//
// A command that disagrees is named in the error ("Type 'true' is not assignable to type '"disagrees: x"'");
// compare `Commands["x"]` with `RustCommands["x"]`.
import type { CommandName, Commands } from "./commands";
import type { RustCommands } from "./commands.rust";

type Keys<T> = T extends unknown ? keyof T : never;
type At<T, K> = T extends unknown ? (K extends keyof T ? T[K] : never) : never;
type Plain = string | number | boolean | null | undefined | void;

/** The fields of `T`, at any depth, that `R` doesn't have: optional ones a plain assignment lets by. */
type Unknown<T, R> = [Exclude<T, Plain>] extends [never]
  ? never
  : unknown extends R
    ? never
    : Exclude<T, Plain> extends readonly (infer A)[]
      ? Exclude<R, Plain> extends readonly (infer B)[]
        ? Unknown<A, B>
        : never
      : string extends Keys<Exclude<T, Plain>>
        ? never
        :
            | Exclude<Keys<Exclude<T, Plain>>, Keys<Exclude<R, Plain>>>
            | {
                [K in Keys<Exclude<T, Plain>> & Keys<Exclude<R, Plain>>]: Unknown<
                  At<Exclude<T, Plain>, K>,
                  At<Exclude<R, Plain>, K>
                >;
              }[Keys<Exclude<T, Plain>> & Keys<Exclude<R, Plain>>];

/** The commands whose arguments Rust wouldn't take, or would leave unread. A channel brings
 * answers, and the compiler compares it that way round. */
type BadArgs = {
  [K in CommandName]: [Commands[K]["args"]] extends [RustCommands[K]["args"]]
    ? [Unknown<Commands[K]["args"], RustCommands[K]["args"]>] extends [never]
      ? never
      : K
    : K;
}[CommandName];

/** The commands whose answer isn't what the interface reads. */
type BadAnswers = {
  [K in CommandName]: [RustCommands[K]["ret"]] extends [Commands[K]["ret"]]
    ? [Unknown<Commands[K]["ret"], RustCommands[K]["ret"]>] extends [never]
      ? never
      : K
    : K;
}[CommandName];

type Agree<Bad extends string> = [Bad] extends [never] ? true : `disagrees: ${Bad}`;
export const argumentsAgree: Agree<BadArgs> = true;
export const answersAgree: Agree<BadAnswers> = true;
