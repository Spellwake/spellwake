-- Include builder facts for this seat's registered cards only. Keep submit entries unchanged.
CREATE OR REPLACE FUNCTION app.read_match_sideboard(p_decision uuid) RETURNS jsonb
LANGUAGE sql STABLE SECURITY DEFINER SET search_path='' AS $$
  SELECT jsonb_build_object(
    'revisionId',r.id,
    'fixedSize',f.key='tlr',
    'minimumMain',(SELECT coalesce(sum(quantity),0)::int FROM (
        SELECT quantity FROM app.deck_entry WHERE revision_id=s.source_revision_id AND section='main'
        UNION ALL SELECT quantity FROM app.deck_custom_entry WHERE revision_id=s.source_revision_id AND section='main'
    ) amounts),
    'cardFacts',(SELECT coalesce(jsonb_object_agg(facts.id,jsonb_build_object(
      'typeLine',facts.type_line,'manaValue',facts.mana_value,'manaCost',facts.mana_cost,'colors',facts.colors
    )), '{}'::jsonb) FROM (
      SELECT DISTINCT c.id,c.type_line,c.mana_value,c.mana_cost,c.colors
      FROM app.deck_entry e JOIN app.card_definition c ON c.id=e.definition_id
      WHERE e.revision_id=r.id AND e.section IN ('main','sideboard')
    ) facts),
    'customNames',(SELECT coalesce(jsonb_object_agg(c.id,c.name),'{}'::jsonb)
      FROM app.deck_custom_entry ce JOIN app.custom_card_revision c ON c.id=ce.custom_card_revision_id
      WHERE ce.revision_id=r.id AND ce.section IN ('main','sideboard')),
    'entries',(SELECT coalesce(jsonb_agg(jsonb_build_object(
      'definitionId',e.definition_id,'printingId',e.printing_id,'section',e.section,'quantity',e.quantity::text)
      ORDER BY e.definition_id,e.printing_id,e.section),'[]'::jsonb)
      FROM app.deck_entry e WHERE e.revision_id=r.id AND e.section IN ('main','sideboard')) ||
      (SELECT coalesce(jsonb_agg(jsonb_build_object(
        'customCardRevisionId',e.custom_card_revision_id,'section',e.section,'quantity',e.quantity::text)
        ORDER BY e.custom_card_revision_id,e.section),'[]'::jsonb)
        FROM app.deck_custom_entry e WHERE e.revision_id=r.id AND e.section IN ('main','sideboard'))
  )
  FROM app.between_game_decision d
  JOIN app.match m ON m.id=d.match_id
  JOIN app.match_seat s ON s.id=d.seat_id AND s.match_id=m.id
  JOIN app.format f ON f.id=m.format_id
  JOIN app.game g ON g.id=d.after_game_id AND g.match_id=m.id
  LEFT JOIN app.game prior ON prior.match_id=m.id AND prior.game_index=g.game_index-1
  LEFT JOIN app.between_game_decision prev ON prev.after_game_id=prior.id AND prev.seat_id=s.id AND prev.state='answered'
  JOIN app.deck_revision r ON r.id=coalesce(prev.selected_deck_revision_id,s.source_revision_id) AND r.sealed_at IS NOT NULL
  JOIN app.deck l ON l.id=r.deck_id AND l.source_kind='account'
  WHERE d.id=p_decision AND s.controller_kind='human' AND s.account_id=app.current_account_id()
    AND (l.account_id=s.account_id OR app.has_sideboard_loan(m,s,r.id) OR (m.mode='open' AND NOT m.competitive AND m.share_host_decks AND l.account_id=m.host_id))
    AND d.state='pending' AND d.decision_kind='sideboard' AND m.state='between_games'
    AND m.current_game_id IS NULL AND m.availability='available'
    AND (d.deadline_at IS NULL OR d.deadline_at>statement_timestamp())
$$;
