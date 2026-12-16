using System;
using System.Collections.Generic;
using System.Text;
using System.Threading;
using CX.Framework;

namespace CX.Services.Chat.Core;

/// <summary>
/// The chat input line as pure Unicode state backed by <c>cx_core::chat_core::RustEditBuffer</c>: text,
/// a caret, an optional selection anchor, an undo/redo history and an input-history ring. Feature toggles
/// arrive as parameters; this class never reads a knob.
/// </summary>
public sealed class EditBuffer : IDisposable
{
    /// <summary>Max input lines kept for up/down recall.</summary>
    private const int HistoryCap = 100;

    /// <summary>Max input length. ponytail: vanilla's chat edit is unbounded (its edit max-length is -1);
    /// this is CX's own runaway-paste guard, set far above any real chat line, not a vanilla-parity value.</summary>
    public const int MaxLength = 4000;

    private nint _handle = RustHost.ChatEditNew();

    ~EditBuffer()
    {
        nint h = Interlocked.Exchange(ref _handle, 0);
        if (h != 0) RustHost.ChatEditFree(h);
    }

    public void Dispose()
    {
        nint h = Interlocked.Exchange(ref _handle, 0);
        if (h != 0) RustHost.ChatEditFree(h);
        GC.SuppressFinalize(this);
    }

    /// <summary>Current caret position, clamped to [0, length].</summary>
    public int Cursor { get { try { return RustHost.ChatEditCursor(_handle); } finally { GC.KeepAlive(this); } } }

    /// <summary>The full edit text.</summary>
    public string Text { get { try { return RustHost.ChatEditText(_handle); } finally { GC.KeepAlive(this); } } }

    /// <summary>The line's length in UTF-16 units (like <see cref="Cursor"/>).</summary>
    public int Length { get { try { return RustHost.ChatEditLength(_handle); } finally { GC.KeepAlive(this); } } }

    /// <summary>True while a selection range is active.</summary>
    public bool HasSelection { get { try { return RustHost.ChatEditHasSelection(_handle); } finally { GC.KeepAlive(this); } } }

    /// <summary>Normalized selection bounds [start, end) in UTF-16 indices (like <see cref="Cursor"/>),
    /// or null when nothing is selected. The renderer highlights this range.</summary>
    public (int start, int end)? Selection { get { try { return RustHost.ChatEditSelection(_handle); } finally { GC.KeepAlive(this); } } }

    /// <summary>The currently selected substring (empty when nothing is selected).</summary>
    public string SelectedText { get { try { return RustHost.ChatEditSelectedText(_handle); } finally { GC.KeepAlive(this); } } }

    /// <summary>The recall ring, oldest first. A snapshot copy — cold, read only to persist the ring.</summary>
    public IReadOnlyList<string> History { get { try { return RustHost.ChatEditHistory(_handle); } finally { GC.KeepAlive(this); } } }

    /// <summary>Decode finished UTF-8 codepoints and insert at the caret (the paste/programmatic path).</summary>
    public void InsertUtf8(ReadOnlySpan<byte> utf8) => Insert(Encoding.UTF8.GetString(utf8));

    /// <summary>Insert text at the caret, replacing any active selection first. The paste/programmatic
    /// path: one undo step of its own and never pairs; surrounding auto-pairs shift with it.</summary>
    public void Insert(string s) { try { RustHost.ChatEditInsert(_handle, s); } finally { GC.KeepAlive(this); } }

    /// <summary>
    /// The typing path (SDL_TEXTINPUT): insert at the caret, coalescing consecutive chars into one undo
    /// step per word. With <paramref name="pairs"/> a lone bracket/quote/asterisk wraps the selection,
    /// auto-closes, or steps over a matching auto-inserted or balanced closing mark.
    /// </summary>
    public void Type(string s, bool pairs) { try { RustHost.ChatEditType(_handle, s, pairs); } finally { GC.KeepAlive(this); } }

    /// <summary>Delete the char before the caret, the selection if there is one, or — between an empty
    /// auto-inserted pair — both marks as one.</summary>
    public void Backspace() { try { RustHost.ChatEditBackspace(_handle); } finally { GC.KeepAlive(this); } }

    /// <summary>Delete the char at the caret, or the selection if there is one.</summary>
    public void Delete() { try { RustHost.ChatEditDelete(_handle); } finally { GC.KeepAlive(this); } }

    /// <summary>Ctrl+Backspace: delete the selection if there is one, else back to the previous word stop.</summary>
    public void DeleteWordLeft() { try { RustHost.ChatEditDeleteWordLeft(_handle); } finally { GC.KeepAlive(this); } }

    /// <summary>Ctrl+Delete: delete the selection if there is one, else forward to the next word stop.</summary>
    public void DeleteWordRight() { try { RustHost.ChatEditDeleteWordRight(_handle); } finally { GC.KeepAlive(this); } }

    /// <summary>Move the caret left; <paramref name="extend"/> grows/starts a selection.</summary>
    public void MoveLeft(bool extend) { try { RustHost.ChatEditMoveLeft(_handle, extend); } finally { GC.KeepAlive(this); } }
    /// <summary>Move the caret right; <paramref name="extend"/> grows/starts a selection.</summary>
    public void MoveRight(bool extend) { try { RustHost.ChatEditMoveRight(_handle, extend); } finally { GC.KeepAlive(this); } }
    /// <summary>Move the caret one word left (Ctrl+Left); <paramref name="extend"/> grows/starts a selection.
    /// A word stop skips any whitespace to the left, then the run of non-whitespace before it.</summary>
    public void MoveWordLeft(bool extend) { try { RustHost.ChatEditMoveWordLeft(_handle, extend); } finally { GC.KeepAlive(this); } }
    /// <summary>Move the caret one word right (Ctrl+Right); <paramref name="extend"/> grows/starts a selection.</summary>
    public void MoveWordRight(bool extend) { try { RustHost.ChatEditMoveWordRight(_handle, extend); } finally { GC.KeepAlive(this); } }

    /// <summary>Put the caret at <paramref name="pos"/> (mouse click, row navigation), clamped to the line and
    /// snapped left off the middle of a surrogate pair; <paramref name="extend"/> grows/starts a selection.</summary>
    public void SetCaret(int pos, bool extend) { try { RustHost.ChatEditSetCaret(_handle, pos, extend); } finally { GC.KeepAlive(this); } }

    /// <summary>Double-click: select the run holding the char at <paramref name="index"/> (at the line end, the
    /// char before it). A run is whitespace or non-whitespace, the classes the word stops use.</summary>
    public void SelectWordAt(int index) { try { RustHost.ChatEditSelectWordAt(_handle, index); } finally { GC.KeepAlive(this); } }

    /// <summary>Select the whole line (Ctrl+A). No-op appearance on an empty line (anchor==cursor).</summary>
    public void SelectAll() { try { RustHost.ChatEditSelectAll(_handle); } finally { GC.KeepAlive(this); } }

    /// <summary>Move the caret to line start.</summary>
    public void Home(bool extend) { try { RustHost.ChatEditHome(_handle, extend); } finally { GC.KeepAlive(this); } }
    /// <summary>Move the caret to line end.</summary>
    public void End(bool extend) { try { RustHost.ChatEditEnd(_handle, extend); } finally { GC.KeepAlive(this); } }

    /// <summary>Replace [<paramref name="start"/>, <paramref name="end"/>) with <paramref name="with"/> as one
    /// undo step (Tab completion): bounds are clamped, the caret lands after the replacement, selection clears.</summary>
    public void ReplaceRange(int start, int end, string with) { try { RustHost.ChatEditReplaceRange(_handle, start, end, with); } finally { GC.KeepAlive(this); } }

    /// <summary>
    /// Chat shortcuts: if the maximal non-whitespace run ending exactly at the caret has an expansion, swap it in
    /// and return true. The expansion and the space that fired it share one undo step. No-op under a selection.
    /// </summary>
    public bool ExpandBeforeCaret(Func<string, string?> lookup)
    {
        try
        {
            if (!RustHost.ChatEditExpandRange(_handle, out int a, out int b)) return false;
            string word = Text.Substring(a, b - a);
            string? exp = lookup(word);
            if (exp == null) return false;
            return RustHost.ChatEditCommitExpand(_handle, a, exp);
        }
        finally { GC.KeepAlive(this); }
    }

    /// <summary>Undo one step (Ctrl+Z); false when there is nothing left to undo.</summary>
    public bool Undo() { try { return RustHost.ChatEditUndo(_handle); } finally { GC.KeepAlive(this); } }

    /// <summary>Redo one undone step (Ctrl+Y / Ctrl+Shift+Z); false when there is nothing to redo.</summary>
    public bool Redo() { try { return RustHost.ChatEditRedo(_handle); } finally { GC.KeepAlive(this); } }

    /// <summary>
    /// Recall the previous (older) history entry into the edit line, keeping the in-progress line as the draft to
    /// come back to. With <paramref name="prefixSearch"/> only entries starting with that draft are visited.
    /// </summary>
    public void HistoryPrev(bool prefixSearch) { try { RustHost.ChatEditHistoryPrev(_handle, prefixSearch); } finally { GC.KeepAlive(this); } }

    /// <summary>Recall the next (newer) history entry matching the prefix the browse started with, or -- past the
    /// newest -- the saved draft.</summary>
    public void HistoryNext() { try { RustHost.ChatEditHistoryNext(_handle); } finally { GC.KeepAlive(this); } }

    /// <summary>Replace the recall ring (oldest first), keeping the newest <see cref="HistoryCap"/> non-empty
    /// lines and resetting browsing to the live line.</summary>
    public void LoadHistory(IEnumerable<string> lines) { try { RustHost.ChatEditLoadHistory(_handle, lines); } finally { GC.KeepAlive(this); } }

    /// <summary>
    /// Take the current text, push it onto the history ring, and clear the line.
    /// Returns the submitted text (empty submits, and a repeat of the newest entry, are not recorded).
    /// </summary>
    public string Submit() { try { return RustHost.ChatEditSubmit(_handle); } finally { GC.KeepAlive(this); } }

    /// <summary>Replace the whole line (draft restore): caret at the end, no selection, and undo, pair and
    /// history-browsing state all reset. History entries are kept.</summary>
    public void Load(string text) { try { RustHost.ChatEditLoad(_handle, text); } finally { GC.KeepAlive(this); } }

    /// <summary>Reset the line to empty, keeping the history entries.</summary>
    public void Clear() { try { RustHost.ChatEditClear(_handle); } finally { GC.KeepAlive(this); } }

    /// <summary>Feed a string one char at a time, the way SDL_TEXTINPUT delivers it.</summary>
    private static void TypeEach(EditBuffer e, string s, bool pairs)
    {
        foreach (char c in s) e.Type(c.ToString(), pairs);
    }

    /// <summary>
    /// Off-device proof of the editing contract: insert-at-caret, backspace/delete, caret movement,
    /// select+replace, auto-pairs, undo/redo grouping, shortcut expansion and history recall. Logs one
    /// PASS/FAIL line so <c>run-demo.sh</c> surfaces it in cx.log with no game running.
    /// </summary>
    public static void SelfCheck(ExtenderLog log)
    {
        var e = new EditBuffer();
        var check = new Checker(log);

        // insert at caret + mid-line insert (via UTF-8 path, incl. a multi-byte codepoint)
        e.InsertUtf8("héllo"u8);
        check.Expect(e.Text == "héllo" && e.Cursor == 5, "utf8 insert");
        e.MoveLeft(false); e.MoveLeft(false);            // caret between 'l' and 'o'
        e.Insert("X");
        check.Expect(e.Text == "hélXlo" && e.Cursor == 4, "mid-line insert");

        // backspace + delete
        e.Backspace();                                    // removes 'X'
        check.Expect(e.Text == "héllo" && e.Cursor == 3, "backspace");
        e.Delete();                                       // removes 'l' at caret
        check.Expect(e.Text == "hélo", "delete at caret");

        // caret movement bounds
        e.Home(false); check.Expect(e.Cursor == 0, "home");
        e.End(false);  check.Expect(e.Cursor == 4, "end");

        // select + replace
        e.Home(false);
        e.MoveRight(true); e.MoveRight(true);            // select "hé"
        check.Expect(e.SelectedText == "hé", "select range");
        check.Expect(e.Selection is (0, 2), "selection bounds");
        e.Insert("J");                                    // replaces selection
        check.Expect(e.Text == "Jlo" && !e.HasSelection, "replace selection");

        // word-wise movement (Ctrl+arrow) + word-wise selection (Ctrl+Shift+arrow)
        e.Clear(); e.Insert("foo bar baz");
        e.MoveWordLeft(false); check.Expect(e.Cursor == 8, "word-left to last word");
        e.MoveWordLeft(false); check.Expect(e.Cursor == 4, "word-left again");
        e.MoveWordRight(true); check.Expect(e.SelectedText == "bar", "word-right selects a word");
        e.Home(false);
        e.MoveWordRight(true); e.MoveWordRight(true);
        check.Expect(e.SelectedText == "foo bar", "two words selected");

        // length cap: an over-long paste truncates to MaxLength, further input is blocked
        e.Clear(); e.Insert(new string('x', MaxLength + 50));
        check.Expect(e.Text.Length == MaxLength, "length cap truncates paste");
        e.Insert("y"); check.Expect(e.Text.Length == MaxLength, "length cap blocks further input");

        // select-all (Ctrl+A)
        e.Clear(); e.Insert("abcd"); e.Home(false);
        e.SelectAll(); check.Expect(e.SelectedText == "abcd" && e.Cursor == 4, "select-all covers the line");

        // word deletes (Ctrl+Backspace / Ctrl+Delete)
        e.Clear(); e.Insert("foo bar baz");
        e.DeleteWordLeft(); check.Expect(e.Text == "foo bar " && e.Cursor == 8, "delete word left");
        e.Home(false); e.DeleteWordRight();
        check.Expect(e.Text == " bar " && e.Cursor == 0, "delete word right");
        e.Clear(); e.Insert("keep drop"); e.Home(false); e.MoveWordRight(true);
        e.DeleteWordLeft(); check.Expect(e.Text == " drop", "word delete takes the selection when there is one");

        // caret placement + double-click word selection
        e.Clear(); e.Insert("foo bar");
        e.SetCaret(99, false); check.Expect(e.Cursor == 7 && !e.HasSelection, "set-caret clamps to the line end");
        e.SetCaret(4, false); e.SetCaret(7, true);
        check.Expect(e.SelectedText == "bar", "set-caret extends a selection");
        e.SelectWordAt(1); check.Expect(e.SelectedText == "foo" && e.Selection is (0, 3), "select word at index");
        e.SelectWordAt(e.Length); check.Expect(e.SelectedText == "bar", "select word at the line end");
        e.SelectWordAt(3); check.Expect(e.SelectedText == " ", "select whitespace run");

        // tab-completion style range replace
        e.Clear(); e.Insert("/tel Aelar");
        e.ReplaceRange(0, 4, "/tell");
        check.Expect(e.Text == "/tell Aelar" && e.Cursor == 5 && !e.HasSelection, "replace range");
        check.Expect(e.Undo() && e.Text == "/tel Aelar", "replace range is one undo step");

        // auto-pairs: openers close themselves, closers step over
        e.Clear(); e.Type("(", true);
        check.Expect(e.Text == "()" && e.Cursor == 1, "opener auto-closes");
        e.Type("(", true);
        check.Expect(e.Text == "(())" && e.Cursor == 2, "nested opener auto-closes");
        e.Type(")", true); e.Type(")", true);
        check.Expect(e.Text == "(())" && e.Cursor == 4, "typing the closers steps over both");
        e.Clear(); TypeEach(e, "word", true); e.Home(false); e.Type("(", true);
        check.Expect(e.Text == "(word" && e.Cursor == 1, "no auto-close in front of a word");
        e.Clear(); e.Type("*", true); TypeEach(e, "nods", true); e.Type("*", true);
        check.Expect(e.Text == "*nods*" && e.Cursor == 6, "emote pair typed through");
        e.Type("*", true);
        check.Expect(e.Text == "*nods**" && e.Cursor == 7, "a closed pair does not re-pair");
        e.Clear(); e.Type("*", true); e.Type("\"", true);
        check.Expect(e.Text == "*\"\"*" && e.Cursor == 2, "symmetric pairs nest");
        e.Clear(); TypeEach(e, "don't", true);
        check.Expect(e.Text == "don't", "an apostrophe never pairs");
        e.Clear(); e.Insert("*nods"); e.Type("*", true);
        check.Expect(e.Text == "*nods*" && e.Cursor == 6, "a hand-typed emote closes plainly");
        e.Clear(); e.Type("(", true); e.Backspace();
        check.Expect(e.Text == "" && e.Cursor == 0, "backspace removes an auto-inserted pair as one");
        e.Clear(); e.Insert("hi"); e.SelectAll(); e.Type("*", true);
        check.Expect(e.Text == "*hi*" && e.SelectedText == "hi", "the pair wraps the selection");
        e.Type("*", true);
        check.Expect(e.Text == "**hi**" && e.SelectedText == "hi", "a second press nests the wrap");
        e.Clear(); e.Type("(", false);
        check.Expect(e.Text == "(" && e.Cursor == 1, "pairs off inserts plainly");

        // closer step-over survives backspace typos, empty-pair backspace, caret moves, paste, completion, undo, wrap, and recall
        e.Clear(); e.Type("\"", true); TypeEach(e, "hellx", true); e.Backspace(); e.Type("o", true); e.Type("\"", true);
        check.Expect(e.Text == "\"hello\"" && e.Cursor == 7, "quote steps over after backspace typo fix");
        e.Clear(); e.Type("[", true); TypeEach(e, "hellx", true); e.Backspace(); e.Type("o", true); e.Type("]", true);
        check.Expect(e.Text == "[hello]" && e.Cursor == 7, "square bracket steps over after backspace typo fix");
        e.Clear(); e.Type("(", true); TypeEach(e, "hellx", true); e.Backspace(); e.Type("o", true); e.Type(")", true);
        check.Expect(e.Text == "(hello)" && e.Cursor == 7, "paren steps over after backspace typo fix");
        e.Clear(); e.Type("*", true); TypeEach(e, "nodx", true); e.Backspace(); e.Type("s", true); e.Type("*", true);
        check.Expect(e.Text == "*nods*" && e.Cursor == 6, "asterisk steps over after backspace typo fix");

        e.Clear(); e.Type("\"", true); e.Type("a", true); e.Backspace(); e.Type("\"", true);
        check.Expect(e.Text == "\"\"" && e.Cursor == 2, "backspacing to empty quote still steps over closing quote");
        e.Clear(); e.Type("\"", true); e.Type("a", true); e.Backspace(); e.Backspace();
        check.Expect(e.Text == "" && e.Cursor == 0, "backspacing to empty quote allows removing both quotes");
        e.Clear(); e.Type("(", true); e.Type("(", true); e.Backspace(); e.Backspace();
        check.Expect(e.Text == "" && e.Cursor == 0, "nested empty parens remove inner then outer on backspace");

        e.Clear(); e.Type("\"", true); e.SetCaret(1, false); e.Type("\"", true);
        check.Expect(e.Text == "\"\"" && e.Cursor == 2, "set-caret inside empty auto-pair steps over closer");
        e.Clear(); e.Type("\"", true); TypeEach(e, "helo world", true);
        e.SetCaret(4, false); e.Type("l", true); e.SetCaret(12, false); e.Type("\"", true);
        check.Expect(e.Text == "\"hello world\"" && e.Cursor == 13, "mid-quote click edit preserves closer step-over");

        e.Clear(); e.Type("(", true); e.Type("\"", true);
        TypeEach(e, "type someting", true);
        for (int i = 0; i < 4; i++) e.Backspace();
        TypeEach(e, "thing in quotes", true);
        e.Type("\"", true);
        TypeEach(e, " then outside of quotes.", true);
        e.Type(")", true);
        check.Expect(e.Text == "(\"type something in quotes\" then outside of quotes.)" && e.Cursor == e.Length,
                     "nested RP sentence with typo fix steps out of quotes and parens");

        e.Clear(); e.Type("\"", true); TypeEach(e, "say oops", true); e.DeleteWordLeft(); TypeEach(e, "hi", true); e.Type("\"", true);
        check.Expect(e.Text == "\"say hi\"" && e.Cursor == 8, "Ctrl+Backspace inside quotes preserves step-over");
        e.Clear(); e.Type("\"", true); e.Insert("pasted"); e.Type("\"", true);
        check.Expect(e.Text == "\"pasted\"" && e.Cursor == 8, "paste inside quotes preserves step-over");
        e.Clear(); e.Type("[", true); TypeEach(e, "Bo", true); e.ReplaceRange(1, 3, "Borin"); e.Type("]", true);
        check.Expect(e.Text == "[Borin]" && e.Cursor == 7, "range replace inside brackets preserves step-over");
        e.Clear(); e.Type("\"", true); TypeEach(e, "hello ", true); TypeEach(e, "wrld", true); e.Undo(); e.Type("\"", true);
        check.Expect(e.Text == "\"hello\"" && e.Cursor == 7, "undo restores auto-pair step-over");
        e.Clear(); e.Insert("hi"); e.SelectAll(); e.Type("\"", true); e.SetCaret(3, false); e.Type("\"", true);
        check.Expect(e.Text == "\"hi\"" && e.Cursor == 4, "selection wrap tracks closer for step-over");
        e.Clear(); e.Insert("hi"); e.SelectAll(); e.Type("*", true); e.Type("*", true);
        e.SetCaret(4, false); e.Type("*", true); e.Type("*", true);
        check.Expect(e.Text == "**hi**" && e.Cursor == 6, "nested selection wrap steps over both closers");

        e.Load("\"hello\""); e.SetCaret(6, false); e.Type("\"", true);
        check.Expect(e.Text == "\"hello\"" && e.Cursor == 7, "recalled quoted line steps over balanced closing quote");
        e.Load("((brb))"); e.SetCaret(5, false); e.Type(")", true); e.Type(")", true);
        check.Expect(e.Text == "((brb))" && e.Cursor == 7, "recalled OOC line steps over both balanced parens");
        e.Load("[hello]"); e.SetCaret(6, false); e.Type("]", true);
        check.Expect(e.Text == "[hello]" && e.Cursor == 7, "recalled bracketed line steps over balanced closer");
        e.Load("*nods*"); e.SetCaret(5, false); e.Type("*", true);
        check.Expect(e.Text == "*nods*" && e.Cursor == 6, "recalled emote line steps over balanced asterisk");

        e.Load("((brb)"); e.SetCaret(5, false); e.Type(")", true);
        check.Expect(e.Text == "((brb))" && e.Cursor == 6, "unbalanced OOC does not step over missing paren");
        e.Type(")", true);
        check.Expect(e.Text == "((brb))" && e.Cursor == 7, "once balanced, next closer steps over");
        e.Load("((a)) ("); e.SetCaret(3, false); e.Type(")", true);
        check.Expect(e.Text == "((a)) (" && e.Cursor == 4, "balanced pair steps over despite later unclosed opener");
        e.Load("\"foo\"\"bar\""); e.SetCaret(5, false); e.Type("\"", true);
        check.Expect(e.Text == "\"foo\"\"\"bar\"" && e.Cursor == 6, "between adjacent quoted runs does not skip next opener");
        e.Backspace();
        check.Expect(e.Text == "\"foo\"\"bar\"" && e.Cursor == 5, "backspace removes only the typed quote between adjacent quotes");
        e.Backspace();
        check.Expect(e.Text == "\"foo\"bar\"" && e.Cursor == 4, "backspace between non-auto quotes deletes one");
        e.Load("\"foo\"bar\""); e.SetCaret(4, false); e.Type("\"", true);
        check.Expect(e.Text == "\"foo\"\"bar\"" && e.Cursor == 5, "unbalanced trailing quote does not skip next quote");
        e.Load(":)"); e.SetCaret(1, false); e.Type(")", true);
        check.Expect(e.Text == ":))" && e.Cursor == 2, "unmatched emoticon paren inserts plainly");

        e.Clear(); e.Insert(":( "); e.Type("(", true); TypeEach(e, "bar", true); e.Backspace(); e.Type("r", true); e.Type(")", true);
        check.Expect(e.Text == ":( (bar)" && e.Cursor == 8, "live auto-pair after emoticon steps over despite prior opener");
        e.Clear(); e.Type("(", true); e.MoveLeft(false); e.Delete(); e.Type(")", true);
        check.Expect(e.Text == "))" && e.Cursor == 1, "deleting auto-pair opener drops tracked closer");
        e.Clear(); e.Type("(", false); e.Type(")", false); e.MoveLeft(false); e.Type(")", false);
        check.Expect(e.Text == "())" && e.Cursor == 2, "pairs off never steps over closer");
        e.Clear(); e.Type("(", false); e.Type(")", false); e.MoveLeft(false); e.Backspace();
        check.Expect(e.Text == ")" && e.Cursor == 0, "pairs off never double-deletes on backspace");

        // undo/redo: one step per typed word, and a new edit drops the redo stack
        e.Clear(); TypeEach(e, "hello world", true);
        check.Expect(e.Text == "hello world", "typed a line");
        check.Expect(e.Undo() && e.Text == "hello" && e.Cursor == 5, "undo drops the last word");
        check.Expect(e.Undo() && e.Text == "" && !e.Undo(), "undo drops the first word, then nothing");
        check.Expect(e.Redo() && e.Text == "hello", "redo puts the word back");
        check.Expect(e.Redo() && e.Text == "hello world" && !e.Redo(), "redo to the top, then nothing");
        e.Undo(); e.Type("X", true);
        check.Expect(!e.Redo() && e.Text == "helloX", "a new edit clears the redo stack");

        // chat shortcuts: the expansion and the space that fired it undo together
        e.Clear(); TypeEach(e, ";bow", true);
        check.Expect(e.ExpandBeforeCaret(t => t == ";bow" ? "*bows*" : null), "shortcut expands");
        e.Type(" ", true);
        check.Expect(e.Text == "*bows* " && e.Cursor == 7, "the trigger space follows the expansion");
        check.Expect(e.Undo() && e.Text == ";bow" && e.Cursor == 4, "expansion + space undo as one step");
        check.Expect(!e.ExpandBeforeCaret(_ => null), "no expansion without a match for the run");
        e.Clear(); e.Insert("bowx"); e.SetCaret(3, false);
        check.Expect(!e.ExpandBeforeCaret(t => t == "bow" ? "*bows*" : null), "no expansion mid-word");

        // history recall
        e.Clear(); e.Insert("first");  string s1 = e.Submit();
        e.Insert("second"); string s2 = e.Submit();
        check.Expect(s1 == "first" && s2 == "second" && e.Text == "", "submit clears");
        e.HistoryPrev(false); check.Expect(e.Text == "second", "history prev 1");
        e.HistoryPrev(false); check.Expect(e.Text == "first", "history prev 2");
        e.HistoryNext(); check.Expect(e.Text == "second", "history next");
        e.HistoryNext(); check.Expect(e.Text == "", "history next to the empty draft");

        // the in-progress line survives a browse
        e.Clear(); e.Insert("draft");
        e.HistoryPrev(false); check.Expect(e.Text == "second", "browse leaves the draft");
        e.HistoryNext(); check.Expect(e.Text == "draft" && e.Cursor == 5, "the draft comes back");

        // consecutive duplicates are not recorded twice
        e.Clear(); e.Insert("same"); e.Submit();
        e.Insert("same"); e.Submit();
        check.Expect(e.History.Count == 3 && e.History[^1] == "same", "a repeat of the newest entry is not recorded");

        // prefix search (Up/Down over the entries starting with what is typed)
        e.LoadHistory(new[] { "*waves*", "", "hello", "*walks*" });
        check.Expect(e.History.Count == 3 && e.History[0] == "*waves*", "load history skips empty lines");
        e.Insert("*wa");
        e.HistoryPrev(true); check.Expect(e.Text == "*walks*", "prefix search finds the newest match");
        e.HistoryPrev(true); check.Expect(e.Text == "*waves*", "prefix search skips a non-match");
        e.HistoryPrev(true); check.Expect(e.Text == "*waves*", "prefix search holds at the oldest match");
        e.HistoryNext(); check.Expect(e.Text == "*walks*", "prefix search comes back down");
        e.HistoryNext(); check.Expect(e.Text == "*wa", "prefix search returns the draft");
        e.Clear(); TypeEach(e, "*wa", true);
        e.HistoryPrev(true); check.Expect(e.Text == "*walks*", "prefix search leaves out the auto-closed mark after the caret");
        e.HistoryNext(); e.Type("*", true);
        check.Expect(e.Text == "*wa*" && e.Cursor == 4, "the draft comes back with its caret and steps over its closing mark");

        // the ring keeps only the newest HistoryCap lines
        var many = new string[HistoryCap + 10];
        for (int i = 0; i < many.Length; i++) many[i] = $"line{i}";
        e.LoadHistory(many);
        check.Expect(e.History.Count == HistoryCap && e.History[^1] == $"line{many.Length - 1}", "history cap keeps the newest");

        // Load replaces the line and forgets the undo trail
        e.Load("restored");
        check.Expect(e.Text == "restored" && e.Cursor == 8 && !e.Undo(), "load restores a draft with no undo trail");

        log.Info(check.Ok ? "EditBuffer.SelfCheck PASS" : "EditBuffer.SelfCheck had FAILURES");
    }
}
