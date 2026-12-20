# Copy to dataset.local.sh (not committed) and list the files of your benchmark slice.
# Print one "<INGESTION_NAME> <file>" line per upload. INGESTION_NAME is the upper-cased
# ingestion key from the configurator's lock file; a file may feed more than one ingestion.
list_slice_files() {
  local D="$DATA"; shopt -s nullglob
  for f in "$D"/orders/*.csv;      do echo "ORDERS_MANUAL $f"; done
  for f in "$D"/settlement/*.csv;  do echo "SETTLEMENT_MANUAL $f"; done
  for f in "$D"/bank/*.xlsx;       do echo "BANK_MANUAL $f"; done
}
