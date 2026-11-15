const GROUPS: { title: string; rows: [keys: string, what: string][] }[] = [
  {
    title: "Anywhere",
    rows: [
      ["Ctrl K", "Find a page, search inside pages, run a command"],
      ["Ctrl N", "New page"],
      ["Ctrl D", "Today's Journal entry"],
      ["Ctrl Shift Space", "Quick capture into the Inbox"],
      ["Ctrl 1", "Life"],
      ["Ctrl 2", "Projects"],
      ["Ctrl 3", "Collections"],
      ["Ctrl 4", "Keys"],
      ["Ctrl 5", "Documents"],
      ["Ctrl 6", "Organizer"],
      ["Ctrl 7", "Mail"],
      ["Ctrl \\", "Show or hide the side panel"],
      ["Ctrl Shift E", "Export the open page as Markdown"],
      ["Ctrl Shift L", "Lock the vault"],
      ["Ctrl /", "This list"],
    ],
  },
  {
    title: "Writing",
    rows: [
      ["/", "Open the insert menu"],
      ["[[", "Link to another page"],
      ["Ctrl V", "Paste a picture"],
      ["Ctrl B", "Bold"],
      ["Ctrl I", "Italic"],
      ["Ctrl U", "Underline"],
      ["Ctrl Shift S", "Strikethrough"],
      ["Ctrl E", "Inline code"],
      ["Ctrl Shift H", "Highlight"],
      ["Alt ↑", "Move the block up"],
      ["Alt ↓", "Move the block down"],
      ["Ctrl Shift D", "Duplicate the block"],
      ["Tab", "Indent a list item"],
      ["Ctrl Z", "Undo"],
    ],
  },
  {
    title: "Type at the start of a line",
    rows: [
      ["#", "Heading (## and ### for smaller ones)"],
      ["-", "Bullet list"],
      ["1.", "Numbered list"],
      ["[]", "To-do list"],
      [">", "Quote"],
      ["```", "Code block"],
      ["---", "Divider"],
    ],
  },
  {
    title: "Type anywhere",
    rows: [
      ["**text**", "Bold"],
      ["*text*", "Italic"],
      ["`text`", "Inline code"],
      ["==text==", "Highlight"],
      ["$x^2$", "Inline equation"],
      ["$$x^2$$", "Displayed equation"],
      ["#tag", "Tag the page"],
      ["->", "Arrow →"],
    ],
  },
];

export function ShortcutSheet({ onClose }: { onClose: () => void }) {
  return (
    <div className="overlay" onMouseDown={onClose}>
      <div
        className="sheet"
        role="dialog"
        aria-label="Keyboard shortcuts"
        onMouseDown={(event) => event.stopPropagation()}
      >
        <header className="sheet-head">
          <h2>Keyboard shortcuts</h2>
          <span className="keys">
            <kbd>Esc</kbd>
          </span>
        </header>
        <div className="sheet-grid">
          {GROUPS.map((group) => (
            <section key={group.title}>
              <h3 className="sheet-title">{group.title}</h3>
              <dl className="sheet-rows">
                {group.rows.map(([keys, what]) => (
                  <div key={keys} className="sheet-row">
                    <dt className="keys">
                      {keys.split(" ").map((key) => (
                        <kbd key={key}>{key}</kbd>
                      ))}
                    </dt>
                    <dd>{what}</dd>
                  </div>
                ))}
              </dl>
            </section>
          ))}
        </div>
      </div>
    </div>
  );
}
