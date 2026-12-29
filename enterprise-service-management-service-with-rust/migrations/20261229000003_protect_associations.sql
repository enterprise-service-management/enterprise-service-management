-- An association can now be removed without erasing the case. Apply the same
-- protection to a direct deletion and to cleanup by erase_case_records().
CREATE FUNCTION protect_case_association() RETURNS trigger LANGUAGE plpgsql SECURITY INVOKER AS $$
BEGIN
  IF TG_TABLE_NAME = 'case_links' THEN
    IF EXISTS (SELECT FROM cases WHERE id IN (OLD.from_case, OLD.to_case) AND legal_hold)
      THEN RETURN NULL; END IF;
  ELSIF EXISTS (SELECT FROM cases WHERE id = OLD.case_id AND legal_hold) THEN
    RETURN NULL;
  END IF;
  RETURN OLD;
END $$;

CREATE TRIGGER protect_case_links BEFORE DELETE ON case_links
  FOR EACH ROW EXECUTE FUNCTION protect_case_association();
CREATE TRIGGER protect_case_assets BEFORE DELETE ON case_assets
  FOR EACH ROW EXECUTE FUNCTION protect_case_association();
