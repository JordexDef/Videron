function deviceUnlock(bridge,mode,identity,unlock) {
  const status=mode+'Status', enroll='Enroll'+mode, forget='Forget'+mode
  if (!bridge?.[status] || !bridge[enroll] || !unlock) return
  return {
    status:() => bridge[status](...identity),
    enroll:password => bridge[enroll](...identity,password),
    forget:bridge[forget] ? () => bridge[forget](...identity) : undefined,
    unlock
  }
}

// Keep password entry available on every platform and keep the saved keys
// inside the native bridge.
export function deviceUnlocks(bridge,{scope,spaceID='',target=''},{touchID,savedUnlock}) {
  const identity=[scope,spaceID,target]
  return {
    touchID:deviceUnlock(bridge,'TouchID',identity,touchID),
    savedUnlock:deviceUnlock(bridge,'SavedUnlock',identity,savedUnlock)
  }
}
