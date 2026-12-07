import { useEffect, useRef, useState } from 'react';
import { defaultKeymap, history, historyKeymap, indentWithTab } from '@codemirror/commands';
import { json } from '@codemirror/lang-json';
import { yaml } from '@codemirror/lang-yaml';
import { bracketMatching, defaultHighlightStyle, syntaxHighlighting } from '@codemirror/language';
import { Compartment, EditorState } from '@codemirror/state';
import { oneDark } from '@codemirror/theme-one-dark';
import { EditorView, highlightActiveLine, keymap, lineNumbers } from '@codemirror/view';
import { getResolvedTheme, getThemePreference, subscribeThemeSync } from '../lib/theme';

interface CodeConfigEditorProps {
  filePath: string;
  value: string;
  readOnly?: boolean;
  onChange: (next: string) => void;
  onSave?: () => void;
}

export function CodeConfigEditor({
  filePath,
  value,
  readOnly = false,
  onChange,
  onSave,
}: CodeConfigEditorProps) {
  const containerRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<EditorView | null>(null);
  const themeCompartment = useRef(new Compartment());
  const onChangeRef = useRef(onChange);
  const onSaveRef = useRef(onSave);
  onChangeRef.current = onChange;
  onSaveRef.current = onSave;

  const [isDark, setIsDark] = useState(() => getResolvedTheme(getThemePreference()) === 'dark');

  useEffect(() => {
    return subscribeThemeSync((pref) => {
      setIsDark(getResolvedTheme(pref) === 'dark');
    });
  }, []);

  useEffect(() => {
    const parent = containerRef.current;
    if (!parent) return;

    const lower = filePath.toLowerCase();
    const langExt = lower.endsWith('.json') || lower.endsWith('.mcmeta')
      ? [json()]
      : lower.endsWith('.yml') || lower.endsWith('.yaml')
        ? [yaml()]
        : [];

    const lightTheme = EditorView.theme(
      {
        '&': {
          backgroundColor: 'var(--bg-surface)',
          color: 'var(--text-primary)',
          fontFamily: "'JetBrains Mono', ui-monospace, monospace",
          fontSize: '13px',
        },
        '.cm-gutters': {
          backgroundColor: 'var(--bg-elevated)',
          color: 'var(--text-muted)',
          borderRight: '1px solid var(--ring-subtle)',
        },
        '.cm-activeLine': {
          backgroundColor: 'rgba(0, 0, 0, 0.03)',
        },
      },
      { dark: false },
    );

    const fontTheme = EditorView.theme({
      '&': {
        minHeight: '420px',
        maxHeight: '620px',
        fontFamily: "'JetBrains Mono', ui-monospace, monospace",
        fontSize: '13px',
      },
      '.cm-scroller': {
        overflow: 'auto',
        overscrollBehavior: 'contain',
      },
    });

    const state = EditorState.create({
      doc: value,
      extensions: [
        lineNumbers(),
        highlightActiveLine(),
        history(),
        bracketMatching(),
        syntaxHighlighting(defaultHighlightStyle, { fallback: true }),
        ...langExt,
        EditorState.readOnly.of(readOnly),
        keymap.of([
          ...defaultKeymap,
          ...historyKeymap,
          indentWithTab,
          {
            key: 'Mod-s',
            run: () => {
              onSaveRef.current?.();
              return true;
            },
          },
        ]),
        EditorView.updateListener.of((update) => {
          if (update.docChanged) {
            onChangeRef.current(update.state.doc.toString());
          }
        }),
        fontTheme,
        themeCompartment.current.of(isDark ? oneDark : lightTheme),
      ],
    });

    const view = new EditorView({ state, parent });
    viewRef.current = view;

    return () => {
      view.destroy();
      viewRef.current = null;
    };
    // Recreate editor cleanly when switching open files or readOnly mode
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [filePath, readOnly]);

  useEffect(() => {
    const view = viewRef.current;
    if (!view) return;
    const lightTheme = EditorView.theme(
      {
        '&': {
          backgroundColor: 'var(--bg-surface)',
          color: 'var(--text-primary)',
        },
        '.cm-gutters': {
          backgroundColor: 'var(--bg-elevated)',
          color: 'var(--text-muted)',
          borderRight: '1px solid var(--ring-subtle)',
        },
      },
      { dark: false },
    );
    view.dispatch({
      effects: themeCompartment.current.reconfigure(isDark ? oneDark : lightTheme),
    });
  }, [isDark]);

  return (
    <div
      ref={containerRef}
      className="overflow-clip rounded-[10px] shadow-[inset_0_0_0_1px_var(--ring-subtle)]"
    />
  );
}
