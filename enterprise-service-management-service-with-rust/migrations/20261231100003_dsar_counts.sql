-- Subject exports used to record in the audit log how many restricted cases they left out. Those
-- entries are now hidden from anyone outside a restricted department (spec §6.10).
DO $$ DECLARE t text; BEGIN
  FOR t IN SELECT id FROM tenants LOOP
    PERFORM set_config('esm.tenant', t, true);
    INSERT INTO audit_scopes (tenant, seq, department_id)
      SELECT t, a.seq, d.id FROM audit_log a JOIN departments d ON d.tenant = a.tenant
      WHERE a.tenant = t AND a.action = 'compliance.dsar_exported'
        AND a.detail ? 'omitted_restricted_cases'
      ON CONFLICT DO NOTHING;
  END LOOP;
END $$;
